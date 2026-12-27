use super::*;

fn admit_test_infiltrator(game_logic: &mut GameLogic) {
    game_logic.admit_default_locomotors_if_unadmitted();
    let source = r#"
Object TestInfiltrator
 KindOf = INFANTRY SELECTABLE
 Locomotor = SET_NORMAL BasicHumanLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = HijackerUpdate ModuleTag_HijackerUpdate
 End
 Behavior = ConvertToHijackedVehicleCrateCollide ModuleTag_HijackCollide
 End
End
Object TestTank
 KindOf = VEHICLE SELECTABLE
 Locomotor = SET_NORMAL CrusaderLocomotor
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 250
  InitialHealth = 250
 End
End
"#;
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "hijack-chain-infiltrator.ini".into(),
        source.to_owned(),
    )])
    .expect("hijack chain infantry parses");
    game_logic
        .admit_receiving_module_content(content)
        .expect("hijack chain infantry admitted");
}

#[test]
fn hijack_transfers_vehicle_and_updates_team_color() {
    let mut game_logic = GameLogic::new();

    // C++ hijack authority keys on the authored
    // ConvertToHijackedVehicleCrateCollide module, never the object name.  This
    // chain fixture deliberately uses a non-hijacker template spelling.
    admit_test_infiltrator(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);

    let hijacker_id = game_logic
        .create_object("TestInfiltrator", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(4.0, 0.0, 0.0))
        .expect("target should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Hijack { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hijacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // The hijacker walks its Locomotor to the vehicle before C++ HijackerUpdate
    // can take it, so advance real frames until the hijack lands.
    for _ in 0..180 {
        game_logic.frame += 1;
        game_logic.update_movement_for_test(&[hijacker_id, target_id], 1.0 / 30.0);
        game_logic
            .update_ai(&[hijacker_id, target_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        if game_logic
            .host_object(target_id)
            .is_some_and(|target| target.status.hijacked)
        {
            break;
        }
    }

    let target = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(target.team, Team::USA);
    assert_eq!(target.team_color, Team::USA.get_color());
    assert!(
        target.status.hijacked,
        "hijack residual must set OBJECT_STATUS_HIJACKED"
    );
    assert!(target.is_hijacked(), "hijack residual is_hijacked helper");
    assert_eq!(game_logic.car_bomb_registry().hijacks, 1, "hijack counter");
    assert_eq!(
        game_logic.car_bomb_registry().hijacks,
        1,
        "hijack honesty counter"
    );

    let hijacker = game_logic
        .host_object(hijacker_id)
        .expect("hijacker should exist");
    assert!(
        hijacker.status.destroyed,
        "hijacker infantry consumed after steal"
    );
}

#[test]
fn hijack_rejects_already_hijacked_vehicle() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_slice78_hijacker_template(&mut game_logic);

    let hijacker_id = game_logic
        .create_object("Slice78Hijacker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(4.0, 0.0, 0.0))
        .expect("target should be created");
    let frame = game_logic.frame;
    {
        let (target, fixture_partition_target) = game_logic
            .host_object_and_partition_mut(target_id)
            .expect("target should exist");
        target.apply_hijacked_from_with_partition_owner(
            None,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            fixture_partition_target,
        );
    }

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Hijack { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hijacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[hijacker_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let target = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target.team,
        Team::GLA,
        "already-hijacked vehicle must not re-transfer"
    );
    assert_eq!(game_logic.car_bomb_registry().hijacks, 0);
    let hijacker = game_logic
        .host_object(hijacker_id)
        .expect("hijacker should exist");
    assert!(
        !hijacker.status.destroyed,
        "failed re-hijack must not consume infantry"
    );
}

#[test]
fn hijack_command_applies_only_after_unit_reaches_target() {
    let mut game_logic = GameLogic::new();

    admit_test_infiltrator(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    let hijacker_id = game_logic
        .create_object("TestInfiltrator", Team::USA, Vec3::new(150.0, 0.0, 0.0))
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Hijack { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hijacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let target_after_command = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_command.team,
        Team::GLA,
        "hijack should not transfer target immediately on command issue"
    );

    game_logic
        .update_ai(&[hijacker_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    let target_after_far_update = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_far_update.team,
        Team::GLA,
        "hijack should stay pending while hijacker is out of range"
    );

    {
        let ai_entry_frame = game_logic.frame;
        let (hijacker, fixture_partition_hijacker) = game_logic
            .host_object_and_partition_mut(hijacker_id)
            .expect("hijacker should exist");
        hijacker.set_position_with_partition_owner(
            Vec3::new(2.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_hijacker,
        );
        hijacker.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        hijacker.target = Some(target_id);
    }
    game_logic
        .update_ai(&[hijacker_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let target_after_contact = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(target_after_contact.team, Team::USA);

    let hijacker = game_logic
        .host_object(hijacker_id)
        .expect("hijacker should exist");
    assert!(hijacker.status.destroyed);
}

#[test]
fn sabotage_command_applies_only_after_unit_reaches_target() {
    let mut game_logic = GameLogic::new();
    ensure_test_saboteur_template(&mut game_logic);
    ensure_test_power_plant_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    game_logic.get_player_mut(0).unwrap().alliance_team = 0;
    game_logic.get_player_mut(2).unwrap().alliance_team = 1;
    game_logic.get_player_mut(0).unwrap().add_radar(false);

    let saboteur_id = game_logic
        .create_object("GLAInfantrySaboteur", Team::GLA, Vec3::new(150.0, 0.0, 0.0))
        .expect("saboteur should be created");
    let target_id = game_logic
        .create_object("AmericaPowerPlant", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Sabotage { target_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![saboteur_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // Not yet: out of range.
    assert_eq!(game_logic.saboteur.power_plants, 0);
    assert_eq!(
        game_logic
            .get_player_mut_by_team(Team::USA)
            .map(|p| p.power_sabotaged_till_frame)
            .unwrap_or(0),
        0
    );

    game_logic
        .update_ai(&[saboteur_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(game_logic.saboteur.power_plants, 0);

    {
        let ai_entry_frame = game_logic.frame;
        let (saboteur, fixture_partition_saboteur) = game_logic
            .host_object_and_partition_mut(saboteur_id)
            .expect("saboteur should exist");
        saboteur.set_position_with_partition_owner(
            Vec3::new(2.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_saboteur,
        );
        saboteur.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        saboteur.target = Some(target_id);
    }
    game_logic.frame = 30;
    game_logic
        .update_ai(&[saboteur_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    assert!(
        game_logic.saboteur.power_plants >= 1,
        "power sabotage residual must apply on reach"
    );
    let until = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.power_sabotaged_till_frame)
        .unwrap_or(0);
    assert!(
        until > 30,
        "power_sabotaged_till_frame must be set (until={until})"
    );
    assert!(
        !game_logic.get_player(0).unwrap().has_radar(),
        "sabotage contact restricts radar before any resource or player update"
    );
    // Saboteur consumed.
    let sab_alive = game_logic
        .host_object(saboteur_id)
        .map(|s| s.is_alive() && !s.status.destroyed)
        .unwrap_or(false);
    assert!(!sab_alive, "saboteur must be consumed on success");
}

#[test]
fn sabotage_command_rejects_non_structure_targets() {
    let mut game_logic = GameLogic::new();
    ensure_test_saboteur_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);

    let saboteur_id = game_logic
        .create_object("GLAInfantrySaboteur", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("saboteur should be created");
    let target_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Sabotage { target_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![saboteur_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let saboteur = game_logic
        .host_object(saboteur_id)
        .expect("saboteur should exist");
    assert_ne!(saboteur.ai_state(), AIState::SpecialAbility);
    assert_ne!(saboteur.target, Some(target_id));
}

#[test]
fn saboteur_military_factory_disables_production() {
    let mut game_logic = GameLogic::new();
    ensure_test_saboteur_template(&mut game_logic);
    ensure_test_war_factory_template(&mut game_logic);

    let saboteur_id = game_logic
        .create_object("GLAInfantrySaboteur", Team::GLA, Vec3::new(2.0, 0.0, 0.0))
        .expect("saboteur");
    let target_id = game_logic
        .create_object("AmericaWarFactory", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("factory");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Sabotage { target_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![saboteur_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let ai_entry_frame = game_logic.frame;
        let (s, fixture_partition_s) = game_logic
            .host_object_and_partition_mut(saboteur_id)
            .unwrap();
        s.set_position_with_partition_owner(
            Vec3::new(1.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_s,
        );
        s.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        s.target = Some(target_id);
    }
    game_logic.frame = 10;
    game_logic
        .update_ai(&[saboteur_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    assert!(
        game_logic.saboteur.military_disables >= 1,
        "military factory sabotage counter"
    );
    let factory = game_logic.host_object(target_id).expect("factory");
    assert!(
        factory.is_hacked_disabled() || factory.status.disabled_hacked,
        "factory must be DISABLED_HACKED residual"
    );
    assert!(
        factory.status.disabled_hacked_until_frame > 10,
        "disable timer residual"
    );
}

#[test]
fn sabotage_command_rejects_non_saboteur_units() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_power_plant_template(&mut game_logic);

    let tank_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("tank");
    let target_id = game_logic
        .create_object("AmericaPowerPlant", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("plant");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Sabotage { target_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    let tank = game_logic.host_object(tank_id).expect("tank");
    assert_ne!(tank.ai_state(), AIState::SpecialAbility);
    assert_eq!(game_logic.saboteur.sabotages, 0);
}

#[test]
fn snipe_vehicle_command_applies_only_after_unit_reaches_target() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let sniper_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(300.0, 0.0, 0.0))
        .expect("sniper should be created");
    crate::fixture_content::arm_pilot_sniper(game_logic.host_object_mut(sniper_id).unwrap(), 225.0);
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("target should be created");

    let initial_health = game_logic
        .host_object(target_id)
        .expect("target should exist")
        .health
        .current;

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::SnipeVehicle { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![sniper_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let target_after_command = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_command.health.current, initial_health,
        "snipe should not apply immediately on command issue"
    );
    assert!(
        !target_after_command.is_unmanned(),
        "vehicle must remain manned until sniper resolves"
    );

    game_logic
        .update_ai(&[sniper_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    let target_after_far_update = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(
        target_after_far_update.health.current, initial_health,
        "snipe should be pending while sniper is out of KILLPILOT range"
    );
    assert!(!target_after_far_update.is_unmanned());

    {
        let ai_entry_frame = game_logic.frame;
        let (sniper, fixture_partition_sniper) = game_logic
            .host_object_and_partition_mut(sniper_id)
            .expect("sniper should exist");
        // C++ MSG_DO_WEAPON_AT_OBJECT uses GLAJarmenKellVehiclePilotSniperRifle
        // AttackRange 225, not contact radii+4.
        sniper.set_position_with_partition_owner(
            Vec3::new(200.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_sniper,
        );
        sniper.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sniper.target = Some(target_id);
    }
    game_logic
        .update_ai(&[sniper_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");

    let target_after_contact = game_logic
        .host_object(target_id)
        .expect("target should exist");
    // C++ DAMAGE_KILLPILOT: no HP damage; vehicle unmanned + Neutral.
    assert_eq!(
        target_after_contact.health.current, initial_health,
        "kill-pilot residual must not damage vehicle HP"
    );
    assert!(
        target_after_contact.is_unmanned(),
        "snipe must leave vehicle unmanned"
    );
    assert_eq!(
        target_after_contact.team,
        Team::Neutral,
        "sniped vehicle becomes Neutral (gray/unowned)"
    );
    assert!(
        !target_after_contact.can_move(),
        "unmanned vehicle cannot move"
    );
    assert!(
        game_logic.hero_abilities().snipe_kills >= 1,
        "snipe counter must increment"
    );
}

#[test]
fn retail_pilot_metadata_drives_starting_veteran_and_same_owner_recrew() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::VeterancyLevel;

    fn selected_object_source(text: &str, name: &str) -> String {
        let lines = text.lines().collect::<Vec<_>>();
        let header = |line: &str| {
            let mut words = line.split(';').next().unwrap_or("").split_whitespace();
            let kind = words.next()?;
            let name = words.next()?;
            (["Object", "ChildObject", "ObjectReskin"].contains(&kind) && name != "=")
                .then_some(name.to_string())
        };
        let start = lines
            .iter()
            .position(|line| header(line).as_deref() == Some(name))
            .expect("actual retail Object declaration");
        let end = (start + 1..lines.len())
            .find(|&index| header(lines[index]).is_some())
            .unwrap_or(lines.len());
        format!("{}\n", lines[start..end].join("\n"))
    }

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    // CPP VeterancyCrateCollide requires the receiving vehicle's authored
    // IsTrainable fact; the generic TestTank fixture deliberately omits it.
    game_logic
        .templates
        .get_mut("TestTank")
        .expect("TestTank definition")
        .is_trainable = true;

    game_logic.add_player(Player::new(0, Team::USA, "USA 0", true));
    game_logic.add_player(Player::new(1, Team::USA, "USA 1", true));

    let mut files = crate::fixture_content::retail_archive();
    let source = crate::fixture_content::read_retail_ini(&mut files, "Object/AmericaInfantry.ini");
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&source, "AmericaInfantry.ini")
        .expect("parse retail America infantry");
    let pilot_tpl = GameLogic::build_template_from_object_definition(
        "AmericaInfantryPilot",
        parser
            .get_definition("AmericaInfantryPilot")
            .expect("retail pilot definition"),
        None,
    );
    let metadata = pilot_tpl
        .veterancy_crate_collide
        .expect("retail IsPilot metadata");
    assert!(metadata.supports_pilot_recrew());
    assert_eq!(
        metadata.pilot_starting_level(),
        Some(VeterancyLevel::Veteran)
    );
    game_logic.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([
            ("AmericaInfantryPilot.ini".into(), selected_object_source(&source, "AmericaInfantryPilot")),
            ("pilot-companion-fixtures.ini".into(), "Object TestTank\nKindOf = VEHICLE SELECTABLE SCORE\nIsTrainable = Yes\nBuildCost = 600\nTransportSlotCount = 3\nBody = ActiveBody TankBody\nMaxHealth = 250\nInitialHealth = 250\nEnd\nEnd\nObject AmericaInfantryPilotNameOnly\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody NameBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n".into()),
        ]).unwrap(),
    ).unwrap();

    let pilot_id = game_logic
        .create_object_for_player("AmericaInfantryPilot", 0, Vec3::new(2.0, 0.0, 0.0))
        .expect("pilot");
    {
        let p = game_logic.host_object_mut(pilot_id).expect("pilot obj");
        assert_eq!(p.experience.level, VeterancyLevel::Veteran);
        assert_eq!(p.owner_player_id, Some(0));
    }

    // A pilot-named template with no parsed behavior remains ordinary
    // infantry: it starts Rookie and cannot create an Enter order.
    let name_only_id = game_logic
        .create_object_for_player("AmericaInfantryPilotNameOnly", 0, Vec3::new(2.0, 0.0, 2.0))
        .expect("name-only pilot");
    assert_eq!(
        game_logic
            .host_object(name_only_id)
            .expect("name-only object")
            .experience
            .level,
        VeterancyLevel::Rookie,
        "missing IsPilot metadata must fail closed for starting veterancy"
    );
    // A same-faction but different controlling player refuses the PILOT
    // RECREW flavor: C++ VeterancyCrateCollide::isValidToExecute requires
    // other->getControllingPlayer() == getObject()->getControllingPlayer()
    // for m_isPilot.  KillPilot neutralizes the target while preserving
    // owner #1 in ObjectStatus.  The generic Enter order itself is a
    // separate authority: C++ canEnterObject lets ANY non-REJECT_UNMANNED
    // infantry order-enter ANY DISABLED_UNMANNED husk with no controller
    // check (ActionManager.cpp:549-557), so the retail contract is asserted
    // on the two query gates without installing an order.
    let foreign_tank_id = game_logic
        .create_object_for_player("TestTank", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("foreign tank");
    {
        let (t, health_events, ownership_events, partition_manager) = {
            let crate::game_logic::GameLogic {
                objects,
                health_events,
                ownership_events,
                partition_manager,
                ..
            } = &mut game_logic;
            (
                objects
                    .get_mut(&foreign_tank_id)
                    .expect("foreign tank object"),
                health_events,
                ownership_events,
                partition_manager,
            )
        };
        t.apply_kill_pilot_unmanned(
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        t.set_team_with_partition_owner(Team::Neutral, ownership_events, partition_manager);
        t.experience.level = VeterancyLevel::Rookie;
        assert_eq!(t.status.unmanned_owner_player_id, Some(1));
    }
    assert!(
        !game_logic.can_execute_pilot_recrew(pilot_id, foreign_tank_id),
        "pilot recrew flavor must refuse a foreign controlling player"
    );
    assert!(
        game_logic.can_execute_infantry_unmanned_recrew(pilot_id, foreign_tank_id),
        "generic infantry husk takeover stays available (retail any-infantry steal)"
    );
    assert!(
        game_logic
            .host_object(foreign_tank_id)
            .unwrap()
            .is_unmanned(),
        "precondition: unmanned vehicle, no order installed"
    );

    // The name-only impostor has no parsed IsPilot authority, so the PILOT
    // RECREW flavor refuses it even for a same-controller target
    // (VeterancyCrateCollide.cpp:56-61: no module data → no levelsToGain →
    // invalid).  The generic husk-takeover order itself stays available —
    // C++ canEnterObject authorizes ANY non-REJECT_UNMANNED infantry into a
    // DISABLED_UNMANNED husk (ActionManager.cpp:549-557) — so the retail
    // split is asserted on the two query gates without installing an order.
    let tank_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("own tank");
    {
        let (t, health_events, ownership_events, partition_manager) = {
            let crate::game_logic::GameLogic {
                objects,
                health_events,
                ownership_events,
                partition_manager,
                ..
            } = &mut game_logic;
            (
                objects.get_mut(&tank_id).expect("own tank object"),
                health_events,
                ownership_events,
                partition_manager,
            )
        };
        t.apply_kill_pilot_unmanned(
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        t.set_team_with_partition_owner(Team::Neutral, ownership_events, partition_manager);
        t.experience.level = VeterancyLevel::Rookie;
        assert_eq!(t.status.unmanned_owner_player_id, Some(0));
    }
    assert!(
        !game_logic.can_execute_pilot_recrew(name_only_id, tank_id),
        "a template name is not IsPilot authority"
    );
    assert!(
        game_logic.can_execute_infantry_unmanned_recrew(name_only_id, tank_id),
        "generic infantry husk takeover stays available (retail any-infantry steal)"
    );
    assert!(
        game_logic.host_object(tank_id).unwrap().is_unmanned(),
        "precondition: unmanned vehicle, no order installed"
    );

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter { target_id: tank_id },
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![pilot_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    {
        let p = game_logic.host_object(pilot_id).expect("pilot after cmd");
        assert_eq!(p.ai_state(), AIState::Entering);
        assert_eq!(p.target, Some(tank_id));
    }

    game_logic
        .update_ai(&[pilot_id, tank_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let tank = game_logic.host_object(tank_id).expect("tank after recrew");
    assert!(!tank.is_unmanned(), "recrew must clear DISABLED_UNMANNED");
    assert_eq!(tank.team, Team::USA, "recrew transfers pilot team");
    assert_eq!(
        tank.owner_player_id,
        Some(0),
        "recrew restores the exact controlling player, not only its faction"
    );
    assert_eq!(
        tank.experience.level,
        VeterancyLevel::Veteran,
        "pilot veterancy must transfer onto vehicle"
    );
    assert_eq!(
        game_logic.usa_pilot_registry().veterancy_transfers,
        1,
        "veterancy transfer counter"
    );
    assert_eq!(game_logic.usa_pilot_registry().recrews, 1);

    let pilot = game_logic
        .host_object(pilot_id)
        .expect("pilot after recrew");
    // `SlowDeathBehavior` can keep the corpse in the object map for its
    // authored delay, but it is no longer a live/controllable pilot.
    assert!(
        !pilot.is_alive(),
        "pilot infantry must be consumed even when its authored SlowDeath defers removal"
    );
}

fn queue_slice78_hijack_command(
    game_logic: &mut GameLogic,
    hijacker_id: crate::game_logic::ObjectId,
    target_id: crate::game_logic::ObjectId,
) {
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Hijack { target_id },
        player_id: 0,
        command_id: 78,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hijacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
}

#[test]
fn hijack_command_rejects_allied_vehicle_before_movement() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_slice78_hijacker_template(&mut game_logic);
    game_logic.admit_default_locomotors_if_unadmitted();
    game_logic
        .templates
        .get_mut("Slice78Hijacker")
        .expect("hijacker template")
        .set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);

    let mut source_player = Player::new(0, Team::USA, "source", true);
    source_player.alliance_team = 7;
    let mut target_player = Player::new(1, Team::GLA, "target", false);
    target_player.alliance_team = 7;
    game_logic.add_player(source_player);
    game_logic.add_player(target_player);

    let hijacker_id = game_logic
        .create_object_for_player("Slice78Hijacker", 0, Vec3::ZERO)
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object_for_player("TestTank", 1, Vec3::new(3.0, 0.0, 0.0))
        .expect("target should be created");

    queue_slice78_hijack_command(&mut game_logic, hijacker_id, target_id);

    let hijacker = game_logic
        .host_object(hijacker_id)
        .expect("hijacker should exist");
    assert_eq!(hijacker.ai_state(), AIState::Idle);
    assert_eq!(hijacker.target, None);
    assert!(
        !game_logic
            .pending_special_abilities
            .contains_key(&hijacker_id),
        "C++ ActionManager.cpp:849-854 rejects non-ENEMIES before aiEnter"
    );
    let target = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert_eq!(target.owner_player_id, Some(1));
    assert!(!target.status.hijacked);
}

#[test]
fn hijack_contact_revalidates_enemy_relationship() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_slice78_hijacker_template(&mut game_logic);

    let mut source_player = Player::new(0, Team::USA, "source", true);
    source_player.alliance_team = 0;
    let mut target_player = Player::new(1, Team::GLA, "target", false);
    target_player.alliance_team = 1;
    game_logic.add_player(source_player);
    game_logic.add_player(target_player);

    let hijacker_id = game_logic
        .create_object_for_player("Slice78Hijacker", 0, Vec3::ZERO)
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object_for_player("TestTank", 1, Vec3::ZERO)
        .expect("target should be created");
    game_logic.pending_special_abilities.insert(
        hijacker_id,
        crate::game_logic::PendingSpecialAbility::Hijack { target_id },
    );
    {
        let frame = game_logic.frame;
        let hijacker = game_logic
            .host_object_mut(hijacker_id)
            .expect("hijacker should exist");
        hijacker.target = Some(target_id);
        hijacker.set_ai_state(
            AIState::SpecialAbility,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    // Diplomacy changes after the order but before contact. C++ evaluates the
    // crate's ENEMIES gate at execution, so the collision must now refuse.
    for player in game_logic.get_players_mut().values_mut() {
        player.alliance_team = 7;
    }
    game_logic
        .update_ai(&[hijacker_id, target_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let target = game_logic
        .host_object(target_id)
        .expect("target should exist");
    assert!(!target.status.hijacked);
    assert_eq!(target.owner_player_id, Some(1));
    let hijacker = game_logic
        .host_object(hijacker_id)
        .expect("rejected hijacker is not consumed");
    assert!(!hijacker.status.destroyed);
    assert_eq!(hijacker.ai_state(), AIState::Idle);
    assert!(
        !game_logic
            .pending_special_abilities
            .contains_key(&hijacker_id)
    );
}

fn run_slice78_contact_hijack(template_name: &str, transport_kind: bool) -> (GameLogic, crate::game_logic::ObjectId, crate::game_logic::ObjectId) {
    let mut game_logic = GameLogic::new();
    ensure_slice78_hijacker_template(&mut game_logic);
    assert_eq!(
        transport_kind,
        template_name == "Slice78OccupiedTransportVehicle",
        "fixture selector must match the admitted transport KindOf"
    );
    let hijacker_id = game_logic
        .create_object("Slice78Hijacker", Team::USA, Vec3::ZERO)
        .expect("hijacker should be created");
    let target_id = game_logic
        .create_object(template_name, Team::GLA, Vec3::ZERO)
        .expect("target should be created");
    game_logic
        .host_object_mut(target_id)
        .expect("target should exist")
        .occupants
        .push(crate::game_logic::ObjectId(999_999));
    game_logic.pending_special_abilities.insert(
        hijacker_id,
        crate::game_logic::PendingSpecialAbility::Hijack { target_id },
    );
    {
        let frame = game_logic.frame;
        let hijacker = game_logic
            .host_object_mut(hijacker_id)
            .expect("hijacker should exist");
        hijacker.target = Some(target_id);
        hijacker.set_ai_state(
            AIState::SpecialAbility,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[hijacker_id, target_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    (game_logic, hijacker_id, target_id)
}

#[test]
fn hijack_transport_occupancy_gate_is_kindof_exact() {
    let (ordinary_logic, _, ordinary_target) =
        run_slice78_contact_hijack("Slice78OccupiedCargoVehicle", false);
    assert!(
        ordinary_logic
            .host_object(ordinary_target)
            .expect("ordinary cargo vehicle")
            .status
            .hijacked,
        "C++ only vetoes passengers on KINDOF_TRANSPORT, not every container-like vehicle"
    );

    let (transport_logic, transport_hijacker, transport_target) =
        run_slice78_contact_hijack("Slice78OccupiedTransportVehicle", true);
    assert!(
        !transport_logic
            .host_object(transport_target)
            .expect("transport vehicle")
            .status
            .hijacked,
        "occupied KINDOF_TRANSPORT remains vetoed"
    );
    assert!(
        !transport_logic
            .host_object(transport_hijacker)
            .expect("transport hijacker")
            .status
            .destroyed,
        "a vetoed hijack must not consume the hijacker"
    );
}
