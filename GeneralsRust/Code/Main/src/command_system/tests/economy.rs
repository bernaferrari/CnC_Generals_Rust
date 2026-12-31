use super::*;

#[test]
fn queue_upgrade_deducts_once_per_team_and_prevents_duplicate_queue() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    game_logic.add_player(player);

    let mut template = ThingTemplate::new("AmericaSupplyCenter");
    template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);

    let producer_a = Object::new(template.clone(), ObjectId(201), Team::USA);
    let producer_b = Object::new(template, ObjectId(202), Team::USA);
    game_logic.add_object(producer_a);
    game_logic.add_object(producer_b);

    let queue_command = GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: "Upgrade_AmericaSupplyLines".to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(201), ObjectId(202)],
        modifier_keys: ModifierKeys::default(),
    };

    let first_result = system.execute_command(&queue_command, &mut game_logic);
    assert!(first_result == CommandResult::Success);

    let player_after_first = game_logic.get_player(0).expect("player should exist");
    assert_eq!(player_after_first.effective_supplies(),
        4200,
        "upgrade cost should be charged once per team, not per selected unit (retail SupplyLines=800)"
    );
    assert!(
        player_after_first
            .queued_upgrades
            .contains("Upgrade_AmericaSupplyLines")
    );

    let second_result = system.execute_command(&queue_command, &mut game_logic);
    assert!(second_result == CommandResult::InvalidCommand);
}

#[test]
fn queue_upgrade_identity_matches_ini_name_variants() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    game_logic.add_player(player);

    let mut template = ThingTemplate::new("AmericaSupplyCenter");
    template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic.add_object(Object::new(template, ObjectId(251), Team::USA));

    let queue_command = GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: "Upgrade_AmericaSupplyLines".to_string(),
        },
        player_id: 0,
        command_id: 30,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(251)],
        modifier_keys: ModifierKeys::default(),
    };
    assert!(system.execute_command(&queue_command, &mut game_logic) == CommandResult::Success);

    let variant_command = GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: "upgradeamericasupplylines".to_string(),
        },
        player_id: 0,
        command_id: 31,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(251)],
        modifier_keys: ModifierKeys::default(),
    };
    assert_eq!(system.execute_command(&variant_command, &mut game_logic), CommandResult::InvalidCommand, "same upgrade should not be charged twice when naming style differs");

    let cancel_variant = GameCommand {
        command_type: CommandType::CancelUpgrade {
            upgrade_name: "UPGRADE_AMERICA_SUPPLY_LINES".to_string(),
        },
        player_id: 0,
        command_id: 32,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(251)],
        modifier_keys: ModifierKeys::default(),
    };
    assert_eq!(system.execute_command(&cancel_variant, &mut game_logic), CommandResult::Success, "cancel should find the queued upgrade by normalized INI identity");

    let player = game_logic.get_player(0).expect("player should exist");
    assert_eq!(player.effective_supplies(), 5000);
    assert!(player.queued_upgrades.is_empty());
}

#[test]
fn purchase_science_identity_matches_command_name_variants() {
    use crate::game_logic::{Player, Team};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 3000;
    // C++ residual: science purchase points, not supplies.
    player.science_purchase_points = 2;
    player.unlocked_sciences.insert("SCIENCE_AMERICA".into());
    player.unlocked_sciences.insert("SCIENCE_Rank1".into());
    game_logic.add_player(player);

    let purchase_command = GameCommand {
        command_type: CommandType::PurchaseScience {
            science_name: "PaladinTank".to_string(),
        },
        player_id: 0,
        command_id: 40,
        timestamp: SystemTime::now(),
        selected_units: Vec::new(),
        modifier_keys: ModifierKeys::default(),
    };
    assert!(
        system.execute_command(&purchase_command, &mut game_logic) == CommandResult::Success);

    let variant_command = GameCommand {
        command_type: CommandType::PurchaseScience {
            science_name: "paladin_tank".to_string(),
        },
        player_id: 0,
        command_id: 41,
        timestamp: SystemTime::now(),
        selected_units: Vec::new(),
        modifier_keys: ModifierKeys::default(),
    };
    assert_eq!(system.execute_command(&variant_command, &mut game_logic), CommandResult::InvalidCommand, "same science should not be charged twice when naming style differs");

    let player = game_logic.get_player(0).expect("player should exist");
    assert_eq!(player.effective_supplies(),
        3000,
        "science purchase must not spend supplies residual"
    );
    assert_eq!(
        player.science_purchase_points, 1,
        "one point spent residual"
    );
    assert!(
        player.has_unlocked_science("SCIENCE_PaladinTank"),
        "canonical Paladin science residual (Science.ini Rank1)"
    );
}

#[test]
fn sell_refunds_queued_production() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    with_global_data_restored(|| {
        let system = CommandSystem::new();
        let mut game_logic = GameLogic::new();
        // GlobalData SellPercentage is admitted into the receiving world (BuildAssistant::sellObject).
        game_logic.admit_sell_percentage(0.5);
        let mut player = Player::new(0, Team::USA, "USA", true);
        player.resources.supplies = 1_000;
        game_logic.add_player(player);

        let mut barracks = ThingTemplate::new("TestBarracks");
        barracks
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(1_000.0)
            .set_cost(1_000, -1);
        game_logic
            .definitions.templates
            .insert("TestBarracks".to_string(), barracks);

        let mut infantry = ThingTemplate::new("TestInfantry");
        infantry
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0)
            .set_cost(100, 0);
        game_logic
            .definitions.templates
            .insert("TestInfantry".to_string(), infantry);

        let barracks_id = game_logic
            .create_object("TestBarracks", Team::USA, Vec3::ZERO)
            .expect("barracks should be created");

        let queue_command = GameCommand {
            command_type: CommandType::QueueUnitCreate {
                template_name: "TestInfantry".to_string(),
                quantity: 1,
            },
            player_id: 0,
            command_id: 50,
            timestamp: SystemTime::now(),
            // A repeated control-group addition still requests one unit.
            selected_units: vec![barracks_id, barracks_id],
            modifier_keys: ModifierKeys::default(),
        };
        assert!(
            system.execute_command(&queue_command, &mut game_logic) == CommandResult::Success);
        assert_eq!(game_logic.get_player(0).unwrap().effective_supplies(),
            900,
            "queued unit should charge before selling"
        );

        let sell_command = GameCommand {
            command_type: CommandType::Sell {
                object_id: barracks_id,
            },
            player_id: 0,
            command_id: 51,
            timestamp: SystemTime::now(),
            selected_units: vec![barracks_id],
            modifier_keys: ModifierKeys::default(),
        };
        assert!(
            system.execute_command(&sell_command, &mut game_logic) == CommandResult::Success);

        // C++ BuildAssistant::sellObject cancels production at sell start;
        // structure refund deposits when sell finishes (~90 frames).
        assert_eq!(game_logic.get_player(0).unwrap().effective_supplies(),
            1_000,
            "sell start should refund queued production immediately"
        );
        assert!(
            game_logic
                .host_object(barracks_id)
                .map(|object| object.status.sold)
                .unwrap_or(false),
            "sell start should mark structure sold residual"
        );
        assert!(
            game_logic
                .host_object(barracks_id)
                .and_then(|object| object.work.building_data.as_ref())
                .map(|building| building.production_queue.is_empty())
                .unwrap_or(true),
            "sell should drain queued production at sell start"
        );

        // Advance multi-frame sell residual to completion.
        for step in 1..=200u64 {
            game_logic.set_current_frame(step);
            game_logic.update_sell_list();
            game_logic.process_destroy_list();
            if game_logic.host_object(barracks_id).is_none() {
                break;
            }
        }
        assert!(
            game_logic.host_object(barracks_id).is_none(),
            "sell finish should destroy structure"
        );
        assert_eq!(
            game_logic.get_player(0).unwrap().effective_supplies(),
            1_500,
            "selling should refund both the structure sell value and queued production"
        );
    });
}

#[test]
fn sell_refund_uses_global_sell_percentage() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    with_global_data_restored(|| {
        let system = CommandSystem::new();
        let mut game_logic = GameLogic::new();
        // GlobalData SellPercentage is admitted into the receiving world (BuildAssistant::sellObject).
        game_logic.admit_sell_percentage(0.25);
        let mut player = Player::new(0, Team::USA, "USA", true);
        player.resources.supplies = 0;
        game_logic.add_player(player);

        let mut barracks = ThingTemplate::new("TestBarracks");
        barracks
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(1_000.0)
            .set_cost(1_000, -1);
        game_logic
            .definitions.templates
            .insert("TestBarracks".to_string(), barracks);

        let barracks_id = game_logic
            .create_object("TestBarracks", Team::USA, Vec3::ZERO)
            .expect("barracks should be created");

        let sell_command = GameCommand {
            command_type: CommandType::Sell {
                object_id: barracks_id,
            },
            player_id: 0,
            command_id: 52,
            timestamp: SystemTime::now(),
            selected_units: vec![barracks_id],
            modifier_keys: ModifierKeys::default(),
        };
        assert!(
            system.execute_command(&sell_command, &mut game_logic) == CommandResult::Success);

        // Structure refund deposits at sell finish (C++ BuildAssistant::update).
        for step in 1..=200u64 {
            game_logic.set_current_frame(step);
            game_logic.update_sell_list();
            game_logic.process_destroy_list();
            if game_logic.host_object(barracks_id).is_none() {
                break;
            }
        }
        assert!(
            game_logic.host_object(barracks_id).is_none(),
            "sell finish should destroy structure"
        );
        assert_eq!(game_logic.get_player(0).unwrap().effective_supplies(),
            250,
            "sell refund should use GlobalData SellPercentage (effective under economy auth)"
        );
    });
}

#[test]
fn cancel_construction_refunds_full_build_cost() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 0;
    game_logic.add_player(player);

    let mut barracks = ThingTemplate::new("TestBarracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1_000.0)
        .set_cost(1_000, -1);
    game_logic
        .definitions.templates
        .insert("TestBarracks".to_string(), barracks);

    let barracks_id = game_logic
        .create_object_under_construction("TestBarracks", Team::USA, Vec3::ZERO)
        .expect("under-construction barracks should be created").expect("ObjectId");

    let cancel_command = GameCommand {
        command_type: CommandType::DozerCancelConstruct {
            object_id: barracks_id,
        },
        player_id: 0,
        command_id: 60,
        timestamp: SystemTime::now(),
        selected_units: vec![],
        modifier_keys: ModifierKeys::default(),
    };

    assert!(
        system.execute_command(&cancel_command, &mut game_logic) == CommandResult::Success);
    game_logic.update();

    assert!(
        game_logic.host_object(barracks_id).is_none(),
        "cancelled construction should be destroyed"
    );
    assert_eq!(game_logic.get_player(0).unwrap().effective_supplies(),
        1_000,
        "C++ dozer cancel refunds the full build cost"
    );
}

#[test]
fn cancel_construction_rejects_enemy_structure() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.resources.supplies = 0;
    game_logic.add_player(usa);
    let mut gla = Player::new(2, Team::GLA, "GLA", false);
    gla.resources.supplies = 0;
    game_logic.add_player(gla);

    let mut barracks = ThingTemplate::new("TestBarracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1_000.0)
        .set_cost(1_000, -1);
    game_logic
        .definitions.templates
        .insert("TestBarracks".to_string(), barracks);

    let barracks_id = game_logic
        .create_object_under_construction("TestBarracks", Team::USA, Vec3::ZERO)
        .expect("under-construction barracks should be created").expect("ObjectId");

    let cancel_command = GameCommand {
        command_type: CommandType::DozerCancelConstruct {
            object_id: barracks_id,
        },
        player_id: 2,
        command_id: 61,
        timestamp: SystemTime::now(),
        selected_units: vec![],
        modifier_keys: ModifierKeys::default(),
    };

    assert!(
        system.execute_command(&cancel_command, &mut game_logic) == CommandResult::InvalidTarget);
    game_logic.update();

    assert!(
        game_logic.host_object(barracks_id).is_some(),
        "enemy cancel command must not destroy the target"
    );
    assert_eq!(game_logic.get_player(2).unwrap().effective_supplies(),
        0,
        "enemy cancel command must not refund the issuing player"
    );
}

#[test]
fn queue_upgrade_refuses_when_production_queue_full() {
    use crate::game_logic::buildings::{
        BuildingData, BuildingType, DEFAULT_PRODUCTION_QUEUE_LIMIT, ProductionItem, ProductionKind,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_FLASHBANG;
    use crate::game_logic::{KindOf, Player, Resources, Team, ThingTemplate};

    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut bar = ThingTemplate::new("AmericaBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaBarracks".into(), bar);
    let bid = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    {
        let o = logic.host_object_mut(bid).unwrap();
        o.owner_player_id = Some(0);
        let mut bd = BuildingData::new(BuildingType::Barracks);
        for i in 0..DEFAULT_PRODUCTION_QUEUE_LIMIT {
            bd.production_queue.push(ProductionItem {
                runtime_entry_identity: 0,
                template_name: format!("Filler{i}"),
                progress: 0.0,
                total_time: 10.0,
                construction_frames: 0,
                cost: Resources {
                    supplies: 0,
                    power: 0,
                },
                quantity_total: 1,
                quantity_produced: 0,
                kind: ProductionKind::Unit,
            });
        }
        o.work.building_data = Some(Box::new(bd));
    }
    let eligible = |world: &GameLogic| {
        crate::command_executor::CommandExecutor::can_queue_upgrade(
            world, bid, 0, UPGRADE_AMERICA_FLASHBANG,
        )
    };
    assert!(!eligible(&logic));
    let money_before = logic
        .get_player(0)
        .map(|p| p.effective_supplies())
        .unwrap_or(0);
    logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_AMERICA_FLASHBANG.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bid],
        modifier_keys: ModifierKeys::default(),
    });
    struct Notices(Vec<(String, u32)>);
    impl crate::game_logic::ScriptUiEffects for Notices {
        fn weather_visible(&mut self, _: bool) {}
        fn letterbox(
            &mut self,
            _: &mut crate::presentation_frame::camera::SessionCamera,
            _: bool,
            _: bool,
            _: game_engine::common::thing::receiving_module_content::UpgradeTooltipSource<'_>,
            _: bool,
        ) {}
        fn hud_message(&mut self, text: &str, frame: u32) {
            self.0.push((text.to_owned(), frame));
        }
    }
    let mut notices = Notices(Vec::new());
    let frame = logic.get_frame();
    logic.process_commands_with_ui(&mut Some(&mut notices));
    assert_eq!(notices.0, [("GUI:ProductionQueueFull".to_owned(), frame)]);
    let money_after = logic
        .get_player(0)
        .map(|p| p.effective_supplies())
        .unwrap_or(0);
    assert_eq!(
        money_before, money_after,
        "queue-full upgrade must not charge residual"
    );
    assert!(
        !logic
            .get_player(0)
            .map(|p| p.has_queued_upgrade(UPGRADE_AMERICA_FLASHBANG))
            .unwrap_or(true),
        "must not queue upgrade when production queue full"
    );
    // The same producer must be eligible as soon as one slot opens.
    logic.host_object_mut(bid).unwrap().work.building_data.as_mut().unwrap()
        .production_queue.pop();
    assert!(eligible(&logic));
}

#[test]
fn cancel_upgrade_empty_name_cancels_production_head() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_FLASHBANG;
    use crate::game_logic::{
        KindOf, Player, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };

    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    logic.add_player(player);
    let mut bar = ThingTemplate::new("TestBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.definitions.templates.insert("TestBarracks".into(), bar);
    let bid = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
    }

    // Queue via command path so player + building both hold residual.
    logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_AMERICA_FLASHBANG.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bid],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    logic.process_commands();
    assert!(
        logic
            .get_player(0)
            .map(|p| p.has_queued_upgrade(UPGRADE_AMERICA_FLASHBANG))
            .unwrap_or(false)
    );
    let money_after_queue = logic
        .get_player(0)
        .map(|p| p.effective_supplies())
        .unwrap_or(0);

    // Empty name CancelUpgrade → head residual.
    logic.queue_command(GameCommand {
        command_type: CommandType::CancelUpgrade {
            upgrade_name: String::new(),
        },
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bid],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    logic.process_commands();

    assert!(
        !logic
            .get_player(0)
            .map(|p| p.has_queued_upgrade(UPGRADE_AMERICA_FLASHBANG))
            .unwrap_or(true),
        "queued upgrade cleared"
    );
    let q_empty = logic
        .host_object(bid)
        .and_then(|o| o.work.building_data.as_ref())
        .map(|b| b.production_queue.is_empty())
        .unwrap_or(false);
    assert!(q_empty, "building PRODUCTION_UPGRADE head removed");
    let money_after = logic
        .get_player(0)
        .map(|p| p.effective_supplies())
        .unwrap_or(0);
    assert!(
        money_after > money_after_queue,
        "cancel refunds residual cost: before={money_after_queue} after={money_after}"
    );
}

#[test]
fn cancel_upgrade_refunds_only_when_upgrade_is_queued() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 3000;
    game_logic.add_player(player);

    let mut template = ThingTemplate::new("AmericaSupplyCenter");
    template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    let producer = Object::new(template, ObjectId(301), Team::USA);
    game_logic.add_object(producer);

    let queue_command = GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: "Upgrade_AmericaSupplyLines".to_string(),
        },
        player_id: 0,
        command_id: 10,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(301)],
        modifier_keys: ModifierKeys::default(),
    };
    assert!(
        system.execute_command(&queue_command, &mut game_logic) == CommandResult::Success);

    let cancel_command = GameCommand {
        command_type: CommandType::CancelUpgrade {
            upgrade_name: "Upgrade_AmericaSupplyLines".to_string(),
        },
        player_id: 0,
        command_id: 11,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(301)],
        modifier_keys: ModifierKeys::default(),
    };
    assert!(system.execute_command(&cancel_command, &mut game_logic) == CommandResult::Success);

    let player_after_cancel = game_logic.get_player(0).expect("player should exist");
    assert_eq!(player_after_cancel.effective_supplies(),
        3000,
        "cancel should refund the queued upgrade cost"
    );
    assert!(
        !player_after_cancel
            .queued_upgrades
            .contains("Upgrade_AmericaSupplyLines")
    );

    assert_eq!(system.execute_command(&cancel_command, &mut game_logic), CommandResult::InvalidCommand, "cancelling a non-queued upgrade should not issue another refund");
}

#[test]
fn queue_upgrade_requires_constructed_building_source() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 3000;
    game_logic.add_player(player);

    let mut unit_template = ThingTemplate::new("TestUnit");
    unit_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic.add_object(Object::new(unit_template, ObjectId(351), Team::USA));

    let command = GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: "Upgrade_AmericaSupplyLines".to_string(),
        },
        player_id: 0,
        command_id: 12,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(351)],
        modifier_keys: ModifierKeys::default(),
    };

    assert!(system.execute_command(&command, &mut game_logic) == CommandResult::InvalidCommand);
    let player_after = game_logic.get_player(0).expect("player should exist");
    assert_eq!(player_after.effective_supplies(),
        3000,
        "non-producing units must not charge upgrade resources"
    );
    assert!(player_after.queued_upgrades.is_empty());
}

#[test]
fn queue_upgrade_refuses_command_set_without_upgrade_button() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    game_logic.add_player(player);

    let mut template = ThingTemplate::new("AmericaBarracks");
    template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic.add_object(Object::new(template, ObjectId(501), Team::USA));

    let command = GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: "Upgrade_AmericaSupplyLines".to_string(),
        },
        player_id: 0,
        command_id: 40,
        timestamp: SystemTime::now(),
        selected_units: vec![ObjectId(501)],
        modifier_keys: ModifierKeys::default(),
    };
    assert_eq!(system.execute_command(&command, &mut game_logic), CommandResult::InvalidCommand, "Barracks CommandSet has no SupplyLines button");
    let player_after = game_logic.get_player(0).expect("player");
    assert_eq!(player_after.effective_supplies(), 5000);
    assert!(!player_after.has_queued_upgrade("Upgrade_AmericaSupplyLines"));
}

#[test]
fn queued_upgrade_completes_during_simulation_update() {
    use crate::game_logic::{Player, Team};

    let system = CommandSystem::new();
    let mut game_logic = GameLogic::new();
    // Supply explicit rules so another fixture's catalog cannot change this
    // C++ ProductionUpdate completion boundary.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut game_logic,
        "Upgrade_AmericaSupplyLines",
        "PLAYER",
        800,
        30,
    );
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 3000;
    game_logic.add_player(player);

    // Retail AmericaSupplyCenter authors ProductionUpdate; C++ advances
    // upgrade research only through that module (ProductionUpdate.cpp:687-702),
    // and ProductionUpdate::queueUpgrade accepts only an upgrade its CommandSet
    // offers (Object::canProduceUpgrade).
    crate::fixture_content::admit_fixture_content_with_actions(
        &mut game_logic,
        &[crate::fixture_content::FixtureObject::new("AmericaSupplyCenter")
            .kind_of("STRUCTURE SELECTABLE")
            .health(100.0)
            .field("CommandSet = FixtureSupplyCenterSet")
            .module("Behavior = ProductionUpdate FixtureProduction\nEnd")],
        &[],
        "CommandButton FixtureSupplyLines\n Command = PLAYER_UPGRADE\n Upgrade = Upgrade_AmericaSupplyLines\nEnd\nCommandSet FixtureSupplyCenterSet\n 1 = FixtureSupplyLines\nEnd\n",
    );
    let producer = game_logic
        .create_object("AmericaSupplyCenter", Team::USA, glam::Vec3::ZERO)
        .expect("authored producer");

    let command = GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: "Upgrade_AmericaSupplyLines".to_string(),
        },
        player_id: 0,
        command_id: 20,
        timestamp: SystemTime::now(),
        selected_units: vec![producer],
        modifier_keys: ModifierKeys::default(),
    };
    assert!(
        system.execute_command(&command, &mut game_logic) == CommandResult::Success);

    let player_after_queue = game_logic.get_player(0).expect("player should exist");
    assert!(
        player_after_queue
            .queued_upgrades
            .contains("Upgrade_AmericaSupplyLines")
    );
    assert!(
        !player_after_queue
            .unlocked_sciences
            .contains("Upgrade_AmericaSupplyLines")
    );

    // ProductionUpdate.cpp:687-702 increments once per logic frame.
    for _ in 0..899 {
        game_logic.update_with_dt(1.0 / 30.0);
    }
    assert!(
        game_logic
            .get_player(0)
            .unwrap()
            .has_queued_upgrade("Upgrade_AmericaSupplyLines")
    );
    assert!(
        !game_logic
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade("Upgrade_AmericaSupplyLines")
    );
    game_logic.update_with_dt(1.0 / 30.0);
    let player_after_update = game_logic
        .get_player(0)
        .expect("player should exist after update");
    assert!(
        !player_after_update
            .queued_upgrades
            .contains("Upgrade_AmericaSupplyLines")
    );
    assert!(
        player_after_update
            .unlocked_sciences
            .contains("Upgrade_AmericaSupplyLines")
    );
    assert_eq!(system.execute_command(&command, &mut game_logic), CommandResult::InvalidCommand, "completed upgrades should not be queued or charged again");
}
