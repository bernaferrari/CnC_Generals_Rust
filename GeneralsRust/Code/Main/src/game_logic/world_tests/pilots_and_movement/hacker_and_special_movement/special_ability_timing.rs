use super::*;

#[test]
fn special_ability_trigger_queues_ini_trigger_sound() {
    use crate::game_logic::host_hero_abilities::LOTUS_TRIGGER_SOUND;
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    if let Some(template) = game_logic.templates.get_mut("ChinaInfantryBlackLotus") {
        template.leftover_sa_trigger_sound = Some(LOTUS_TRIGGER_SOUND.to_string());
    }
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    {
        let victim = game_logic
            .get_player_mut_by_team(Team::GLA)
            .expect("GLA player");
        victim.resources.supplies = 5_000;
    }
    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("lotus");
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply");
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::StealCashHack { target_id },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let ai_entry_frame = game_logic.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus");
        lotus.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        lotus.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.target = Some(target_id);
    }
    game_logic
        .update_ai(&[lotus_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    // C++ NeedToFace → Unpack → Prep; facing consumes a variable number of
    // ticks at the unit's turn rate — drive to trigger with bounded ticks.
    game_logic.queued_audio_events.clear();
    for _ in 0..1200 {
        if game_logic
            .queued_audio_events
            .iter()
            .any(|event| event.event_type == LOTUS_TRIGGER_SOUND)
        {
            break;
        }
        // Whole logic frames: facing/turning is integrated by movement, not by AI alone.
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|event| event.event_type == LOTUS_TRIGGER_SOUND),
        "leftover_sa trigger must queue INI TriggerSound BlackLotusTrigger, got {:?}",
        game_logic
            .queued_audio_events
            .iter()
            .map(|event| event.event_type.as_str())
            .collect::<Vec<_>>()
    );
    assert!(
        game_logic.queued_audio_events.iter().all(|event| {
            event.event_type != "BlackLotusStealCash"
                && event.event_type != "BlackLotusDisableVehicle"
                && event.event_type != "BlackLotusCaptureBuilding"
        }),
        "leftover_sa trigger must not invent cash/disable/capture SFX names"
    );
}

#[test]
fn special_ability_hot_swap_aborts_in_flight_channel() {
    use crate::game_logic::host_hero_abilities::{SpecialAbilityKind, SpecialAbilityPhase};
    let mut game_logic = GameLogic::new();
    ensure_test_black_lotus_template(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let lotus_id = game_logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("lotus");
    let supply_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply");
    let tank_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("tank");
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::StealCashHack {
            target_id: supply_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let ai_entry_frame = game_logic.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus");
        lotus.set_position_with_partition_owner(
            Vec3::new(100.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        lotus.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.target = Some(supply_id);
    }
    game_logic
        .update_ai(&[lotus_id, supply_id], 1.0)
        .expect("receiving AI operation succeeds");
    game_logic
        .update_ai(&[lotus_id, supply_id], 1.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic
            .hero_abilities()
            .ability_channel(lotus_id)
            .map(|ch| ch.kind),
        Some(SpecialAbilityKind::StealCash)
    );
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DisableVehicleHack { target_id: tank_id },
        player_id: 1,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![lotus_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert!(
        game_logic
            .hero_abilities()
            .ability_channel(lotus_id)
            .is_none(),
        "new leftover SA must onExit the in-flight steal channel"
    );
    {
        let ai_entry_frame = game_logic.frame;
        let (lotus, fixture_partition_lotus) = game_logic
            .host_object_and_partition_mut(lotus_id)
            .expect("lotus");
        lotus.set_position_with_partition_owner(
            Vec3::new(10.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_lotus,
        );
        lotus.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        lotus.target = Some(tank_id);
    }
    game_logic
        .update_ai(&[lotus_id, tank_id], 1.0)
        .expect("receiving AI operation succeeds");
    let kind = game_logic
        .hero_abilities()
        .ability_channel(lotus_id)
        .map(|ch| ch.kind);
    assert!(
        kind != Some(SpecialAbilityKind::StealCash),
        "hot-swap must not keep the steal leftover timer, got {kind:?}"
    );
    let _ = SpecialAbilityPhase::Facing;
}

#[test]
fn burton_flips_180_after_unpack() {
    use crate::game_logic::ChargePlantAbilityMetadata;
    let mut game_logic = GameLogic::new();
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    burton
        .charge_plant_abilities
        .push(ChargePlantAbilityMetadata {
            special_power_template: "SpecialAbilityColonelBurtonTimedCharges".into(),
            unpack_time_ms: 200,
            pack_time_ms: 0,
            pack_unpack_variation_factor: 0.0,
            flee_range_after_completion: 0.0,
            flip_object_after_unpacking: true,
            flip_object_after_packing: false,
            ..Default::default()
        });
    // Turning to face the target is the locomotor's job (C++ AIUpdateInterface turn).
    game_logic.admit_default_locomotors_if_unadmitted();
    burton.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    game_logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let burton_id = game_logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("burton");
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bldg");
    let facing_before = game_logic
        .host_object(burton_id)
        .expect("burton")
        .get_orientation();
    game_logic.queue_pending_special_ability(
        burton_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge { target_id },
    );
    let ai_entry_frame = game_logic.frame;
    if let Some(burton) = game_logic.host_object_mut(burton_id) {
        burton.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        burton.target = Some(target_id);
    }
    // C++ NeedToFace precedes Unpack; the facing slice consumes a variable
    // number of ticks at the unit's turn rate, so a total-delta assert from
    // spawn is timeline-dependent. Capture the orientation at the Unpacking
    // boundary and assert the flip residual itself (~PI across unpack end).
    use crate::game_logic::host_hero_abilities::SpecialAbilityPhase;
    let mut unpack_start_orientation: Option<f32> = None;
    for _ in 0..600 {
        let _ = game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
        let phase = game_logic
            .hero_abilities()
            .ability_channel(burton_id)
            .map(|ch| ch.phase);
        if phase == Some(SpecialAbilityPhase::Unpacking) {
            if unpack_start_orientation.is_none() {
                unpack_start_orientation = Some(
                    game_logic
                        .host_object(burton_id)
                        .expect("burton")
                        .get_orientation(),
                );
            }
        } else if unpack_start_orientation.is_some() {
            break;
        }
    }
    let unpack_start = unpack_start_orientation.expect("channel must reach Unpacking");
    let facing_after = game_logic
        .host_object(burton_id)
        .expect("burton")
        .get_orientation();
    let delta = (facing_after - unpack_start).abs();
    assert!(
        (delta - std::f32::consts::PI).abs() < 0.05,
        "Burton must rotate ~PI after unpack (unpack_start={unpack_start} after={facing_after})"
    );
}

#[test]
fn plant_start_range_requires_approach_los() {
    let mut blocked = GameLogic::new();
    ensure_test_structure_template(&mut blocked);
    ensure_test_player_for_team(&mut blocked, Team::USA);
    ensure_test_player_for_team(&mut blocked, Team::GLA);
    install_test_mid_ridge(&mut blocked);
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    blocked
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let burton_id = blocked
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(-80.0, 0.0, 0.0),
        )
        .expect("burton");
    let target_id = blocked
        .create_object("TestBuilding", Team::GLA, Vec3::new(80.0, 0.0, 0.0))
        .expect("bldg");
    let ai_entry_frame = blocked.frame;
    if let Some(unit) = blocked.host_object_mut(burton_id) {
        unit.set_selection_radius(80.0);
        unit.target = Some(target_id);
        unit.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    if let Some(target) = blocked.host_object_mut(target_id) {
        target.set_selection_radius(80.0);
    }
    blocked.queue_pending_special_ability(
        burton_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge { target_id },
    );
    blocked
        .update_ai(&[burton_id, target_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        blocked
            .hero_abilities()
            .ability_channel(burton_id)
            .is_none(),
        "blocked terrain LOS must not start Burton plant unpack"
    );

    let mut clear = GameLogic::new();
    ensure_test_structure_template(&mut clear);
    ensure_test_player_for_team(&mut clear, Team::USA);
    ensure_test_player_for_team(&mut clear, Team::GLA);
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    clear
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let burton_id = clear
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(-80.0, 0.0, 0.0),
        )
        .expect("burton");
    let target_id = clear
        .create_object("TestBuilding", Team::GLA, Vec3::new(80.0, 0.0, 0.0))
        .expect("bldg");
    let ai_entry_frame = clear.frame;
    if let Some(unit) = clear.host_object_mut(burton_id) {
        unit.set_selection_radius(80.0);
        unit.target = Some(target_id);
        unit.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    if let Some(target) = clear.host_object_mut(target_id) {
        target.set_selection_radius(80.0);
    }
    clear.queue_pending_special_ability(
        burton_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge { target_id },
    );
    clear
        .update_ai(&[burton_id, target_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        clear.hero_abilities().ability_channel(burton_id).is_some(),
        "clear LOS in start range must begin Burton plant leftover channel"
    );
}

#[test]
fn burton_and_tnt_plant_reject_bridges() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let mut bridge = ThingTemplate::new("TestBridge");
    bridge
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Bridge)
        .add_kind_of(KindOf::Selectable)
        .set_health(2000.0);
    game_logic.templates.insert("TestBridge".into(), bridge);
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let mut hunter = ThingTemplate::new("ChinaInfantryTankHunter");
    hunter
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    hunter
        .special_power_modules
        .push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: None,
            module_kind: SpecialPowerModuleKind::SpecialAbility,
            special_power_template: "SpecialAbilityTankHunterTNTAttack".into(),
            special_power_template_id: 1,
            command_power: Some(SpecialPowerType::TankHunterTnt),
            reload_time_frames: 225,
            required_science: None,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: true,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    game_logic
        .templates
        .insert("ChinaInfantryTankHunter".into(), hunter);

    let burton_id = game_logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("burton");
    let hunter_id = game_logic
        .create_object(
            "ChinaInfantryTankHunter",
            Team::China,
            Vec3::new(4.0, 0.0, 0.0),
        )
        .expect("hunter");
    let bridge_id = game_logic
        .create_object("TestBridge", Team::GLA, Vec3::ZERO)
        .expect("bridge");
    // C++ SpecialPowerModule ctor arms parsed modules with their authored
    // ReloadTime at creation; clear it so the click gate sees a ready power.
    game_logic
        .host_object_mut(hunter_id)
        .expect("hunter")
        .set_special_power_ready_seconds(&SpecialPowerType::TankHunterTnt, 0.0);

    game_logic.queue_command(GameCommand {
        command_type: CommandType::PlantTimedDemoCharge {
            target_id: bridge_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![burton_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert!(
        game_logic.pending_special_ability(burton_id).is_none(),
        "Burton command must not queue a plant on a bridge"
    );

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::TankHunterTnt,
            target: PowerTarget::Object(bridge_id),
        },
        player_id: 1,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hunter_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert!(
        game_logic.pending_special_ability(hunter_id).is_some(),
        "Tank Hunter TNT must queue a leftover-legal plant on a bridge"
    );

    game_logic.queue_pending_special_ability(
        burton_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge {
            target_id: bridge_id,
        },
    );
    let ai_entry_frame = game_logic.frame;
    if let Some(burton) = game_logic.host_object_mut(burton_id) {
        burton.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        burton.target = Some(bridge_id);
    }
    game_logic
        .update_ai(&[burton_id, bridge_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic.pending_special_ability(burton_id).is_none(),
        "plant tick must abort a Burton charge already queued on a bridge"
    );

    game_logic.queue_pending_special_ability(
        hunter_id,
        crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge {
            target_id: bridge_id,
        },
    );
    let ai_entry_frame = game_logic.frame;
    if let Some(hunter) = game_logic.host_object_mut(hunter_id) {
        hunter.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        hunter.target = Some(bridge_id);
    }
    game_logic
        .update_ai(&[hunter_id, bridge_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic.pending_special_ability(hunter_id).is_some()
            || game_logic.tank_hunter_tnt_plants() > 0,
        "Tank Hunter plant tick must not abort a leftover-legal bridge"
    );
}

#[test]
fn tank_hunter_tnt_cooldown_uses_preparation_and_accepts_script_reset() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};
    let mut game_logic = GameLogic::new();
    crate::fixture_content::admit_retail_remote_c4(&mut game_logic);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    let mut hunter = game_logic.templates["ChinaInfantryTankHunter"].clone();
    hunter
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    hunter
        .special_power_modules
        .push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: None,
            module_kind: SpecialPowerModuleKind::SpecialAbility,
            special_power_template: "SpecialAbilityTankHunterTNTAttack".into(),
            special_power_template_id: 1,
            command_power: Some(SpecialPowerType::TankHunterTnt),
            reload_time_frames: 225,
            required_science: None,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: true,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    hunter.charge_plant_abilities.push(crate::game_logic::ChargePlantAbilityMetadata {
        special_power_template: "SpecialAbilityTankHunterTNTAttack".into(),
        special_object: Some("TNTStickyBomb".into()),
        max_special_objects: 2,
        ..Default::default()
    });
    game_logic
        .templates
        .insert("ChinaInfantryTankHunter".into(), hunter);
    let hunter_id = game_logic
        .create_object(
            "ChinaInfantryTankHunter",
            Team::China,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("hunter");
    crate::fixture_content::attach_fixture_module(
        game_logic.host_object_mut(hunter_id).unwrap().template_mut(),
        "SpecialAbility",
        &[("SpecialPowerTemplate", "SpecialAbilityTankHunterTNTAttack")],
    );
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bldg");
    // C++ SpecialPowerModule ctor arms parsed modules with their authored
    // ReloadTime at creation, so the map legitimately holds the spawn-armed
    // countdown. Clear it to isolate the click contract: the click must not
    // consume or restart the charge (consume_at_prep fires at preparation).
    game_logic
        .host_object_mut(hunter_id)
        .expect("hunter")
        .set_special_power_ready_seconds(&SpecialPowerType::TankHunterTnt, 0.0);
    let issue_tnt = |world: &mut GameLogic, target| {
        world.queue_command(GameCommand {
            command_type: CommandType::DoSpecialPower {
                power_type: SpecialPowerType::TankHunterTnt,
                target: PowerTarget::Object(target),
            },
            player_id: 1,
            command_id: 1,
            timestamp: std::time::SystemTime::now(),
            selected_units: vec![hunter_id],
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
        world.process_commands();
    };
    issue_tnt(&mut game_logic, target_id);
    assert!(game_logic.pending_special_ability(hunter_id).is_some());
    assert_eq!(
        game_logic.host_object(hunter_id).unwrap()
            .special_power_countdown_seconds(&SpecialPowerType::TankHunterTnt),
        0.0,
        "TNT must not start reload at click"
    );

    let (hunter, partition) = game_logic.host_object_and_partition_mut(hunter_id).unwrap();
    hunter.set_position_with_partition_owner(
        Vec3::new(-2.0, 0.0, 0.0),
        0,
        &mut Default::default(),
        partition,
    );
    crate::fixture_content::locomote(
        hunter,
        &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"],
    );
    for _ in 0..200 {
        game_logic.frame += 1;
        game_logic.update_ai(&[hunter_id, target_id], LOGIC_FRAME_TIMESTEP).unwrap();
        game_logic.update_movement_for_test(&[hunter_id, target_id], LOGIC_FRAME_TIMESTEP);
        if game_logic.tank_hunter_tnt_plants() == 1
            && game_logic.pending_special_ability(hunter_id).is_none()
        {
            break;
        }
    }
    assert_eq!(game_logic.tank_hunter_tnt_plants(), 1);
    assert!(game_logic.pending_special_ability(hunter_id).is_none());
    assert!(!game_logic.is_special_power_ready_for(hunter_id, &SpecialPowerType::TankHunterTnt));

    let second_target = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(90.0, 0.0, 0.0))
        .expect("second target");
    issue_tnt(&mut game_logic, second_target);
    assert!(game_logic.pending_special_ability(hunter_id).is_none());
    assert!(game_logic.apply_script_special_power_countdown(
        hunter_id,
        "SpecialAbilityTankHunterTNTAttack",
        generals_sim::scripting::special_power_actions::CountdownChange::Set(0),
    ));
    assert!(game_logic.is_special_power_ready_for(hunter_id, &SpecialPowerType::TankHunterTnt));
    issue_tnt(&mut game_logic, second_target);
    assert!(matches!(
        game_logic.pending_special_ability(hunter_id),
        Some(crate::game_logic::PendingSpecialAbility::PlantTimedDemoCharge { target_id })
            if target_id == second_target
    ), "the named countdown is the sole authority for a fresh TNT order");
}
