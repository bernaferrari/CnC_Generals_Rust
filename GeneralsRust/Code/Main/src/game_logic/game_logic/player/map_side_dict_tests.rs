use super::super::pose_owner_tests::isolated_at;
use super::*;

#[test]
fn map_start_money_deposits_onto_initialized_cash() {
    let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

    isolated_at(
        module_path!(),
        "map_start_money_deposits_onto_initialized_cash",
        || {
            let mut player = Player::new(0, Team::USA, "PlyrAmerica", true);
            assert_eq!(player.resources.supplies, Player::DEFAULT_STARTING_MONEY);
            let mut dict = Dict::new();
            dict.set_int(key_player_start_money(), 2_500);
            dict.set_int(key_player_color(), 0x00aa_3311);
            dict.set_ascii_string(key_player_name(), "PlyrAmerica");
            player.apply_map_side_dict(&dict, true, &mut _economy_output);
            assert_eq!(player.resources.supplies, 12_500);
            assert_eq!(player.color_rgb, (0xaa, 0x33, 0x11));
            assert_eq!(player.map_side.map_player_name, "PlyrAmerica");
        },
    );
}

#[test]
fn lobby_cash_is_not_clobbered_by_map_start_money() {
    let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

    isolated_at(
        module_path!(),
        "lobby_cash_is_not_clobbered_by_map_start_money",
        || {
            let mut player = Player::new(0, Team::USA, "Human", true);
            player.resources.supplies = 20_000;
            let mut dict = Dict::new();
            dict.set_int(key_player_start_money(), 2_500);
            player.apply_map_side_dict(&dict, false, &mut _economy_output);
            assert_eq!(player.resources.supplies, 20_000);
        },
    );
}

#[test]
fn handicap_keys_apply_from_dict() {
    let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

    isolated_at(module_path!(), "handicap_keys_apply_from_dict", || {
        let mut player = Player::new(0, Team::USA, "P", true);
        let mut dict = Dict::new();
        dict.set_real(
            NameKeyGenerator::name_to_key("HANDICAP_BUILDCOST_BUILDINGS"),
            0.75,
        );
        player.apply_map_side_dict(&dict, false, &mut _economy_output);
        assert!((player.handicap_build_cost_multiplier(true) - 0.75).abs() < f32::EPSILON);
        assert!((player.handicap_build_cost_multiplier(false) - 1.0).abs() < f32::EPSILON);
    });
}

#[test]
fn object_upgrade_does_not_complete_into_player_set() {
    let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

    isolated_at(
        module_path!(),
        "object_upgrade_does_not_complete_into_player_set",
        || {
            let mut player = Player::new(0, Team::China, "China", true);
            player.resources.supplies = 10_000;
            let cost = Resources {
                supplies: 100,
                power: 0,
            };
            assert!(player.queue_upgrade(
                "Upgrade_ChinaOverlordBattleBunker",
                &cost,
                UpgradeType::Object,
                &mut _economy_output,
            ));
            player.complete_researched_upgrade(
                "Upgrade_ChinaOverlordBattleBunker",
                UpgradeType::Object,
            );
            assert!(
                !player.has_unlocked_upgrade("Upgrade_ChinaOverlordBattleBunker"),
                "OBJECT upgrades must not enter the player completed set"
            );
            assert!(
                player.queue_upgrade(
                    "Upgrade_ChinaOverlordBattleBunker",
                    &cost,
                    UpgradeType::Object,
                    &mut _economy_output,
                ),
                "a second unit must still be able to queue the same OBJECT upgrade"
            );
        },
    );
}

#[test]
fn player_upgrade_still_refuses_duplicate_queue() {
    let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

    isolated_at(
        module_path!(),
        "player_upgrade_still_refuses_duplicate_queue",
        || {
            let mut player = Player::new(0, Team::USA, "USA", true);
            player.resources.supplies = 10_000;
            let cost = Resources {
                supplies: 100,
                power: 0,
            };
            assert!(player.queue_upgrade(
                "Upgrade_AmericaSupplyLines",
                &cost,
                UpgradeType::Player,
                &mut _economy_output,
            ));
            assert!(!player.queue_upgrade(
                "Upgrade_AmericaSupplyLines",
                &cost,
                UpgradeType::Player,
                &mut _economy_output,
            ));
            player.complete_researched_upgrade(
                "Upgrade_AmericaSupplyLines",
                UpgradeType::Player,
            );
            assert!(player.has_unlocked_upgrade("Upgrade_AmericaSupplyLines"));
            assert!(!player.queue_upgrade(
                "Upgrade_AmericaSupplyLines",
                &cost,
                UpgradeType::Player,
                &mut _economy_output,
            ));
        },
    );
}

#[test]
fn handicap_time_keys_apply_from_dict() {
    let mut _economy_output = crate::game_logic::host_economy_log::EconomyEvents::default();

    isolated_at(module_path!(), "handicap_time_keys_apply_from_dict", || {
        let mut player = Player::new(0, Team::USA, "P", true);
        let mut dict = Dict::new();
        dict.set_real(
            NameKeyGenerator::name_to_key("HANDICAP_BUILDTIME_BUILDINGS"),
            0.5,
        );
        player.apply_map_side_dict(&dict, false, &mut _economy_output);
        assert!((player.handicap_build_time_multiplier(true) - 0.5).abs() < f32::EPSILON);
        assert!((player.handicap_build_time_multiplier(false) - 1.0).abs() < f32::EPSILON);
    });
}

#[test]
fn science_hide_and_disable_gate_purchase() {
    isolated_at(
        module_path!(),
        "science_hide_and_disable_gate_purchase",
        || {
            // C++ Player.cpp:2616-2618 isCapableOfPurchasingScience.
            let mut world = super::GameLogic::new();
            let mut player = Player::new(0, Team::USA, "P", true);
            player.unlocked_sciences.insert("SCIENCE_Rank1".into());
            player.science_purchase_points = 5;
            assert!(player.set_science_availability("SCIENCE_DaisyCutter", "Hidden"));
            assert!(player.is_science_hidden("SCIENCE_DaisyCutter"));
            world.roster.players.insert(0, player);
            assert!(!world.player_can_purchase_science(0, "SCIENCE_DaisyCutter"));
            assert!(!world.attempt_player_science_purchase(0, "SCIENCE_DaisyCutter"));
            let player = world.roster.players.get_mut(&0).unwrap();
            assert!(player.set_science_availability("SCIENCE_DaisyCutter", "Available"));
            assert!(!player.is_science_hidden("SCIENCE_DaisyCutter"));
            assert!(player.set_science_availability("SCIENCE_DaisyCutter", "Disabled"));
            assert!(player.is_science_disabled("SCIENCE_DaisyCutter"));
            assert!(!world.player_can_purchase_science(0, "SCIENCE_DaisyCutter"));
        },
    );
}

#[test]
fn handicap_multiplies_live_build_cost_and_time() {
    isolated_at(
        module_path!(),
        "handicap_multiplies_live_build_cost_and_time",
        || {
            // C++ ThingTemplate.cpp:1508-1527 calcCostToBuild / calcTimeToBuild.
            let mut logic = GameLogic::new();
            let mut p = Player::new(0, Team::USA, "P", true);
            p.map_side.handicap_build_cost_buildings = 0.75;
            p.map_side.handicap_build_time_buildings = 0.5;
            logic.add_player(p);
            let mut factory = ThingTemplate::new("WarFactory");
            factory.add_kind_of(KindOf::Structure);
            logic.definitions.templates.insert("WarFactory".into(), factory);
            assert_eq!(
                logic.modified_build_cost_supplies(0, "WarFactory", 1000),
                750
            );
            let secs = logic.modified_build_time_seconds(0, "WarFactory", 10.0);
            // 10s * 30 = 300 frames * 0.5 handicap = 150 frames + 0.25 encoding / 30.
            let expected = (150.0 + 0.25) / 30.0;
            assert!(
                (secs - expected).abs() < 1e-5,
                "handicap time seconds {secs} vs {expected}"
            );
        },
    );
}

#[test]
fn live_build_cost_preserves_cpp_rounding_before_handicap() {
    isolated_at(
        module_path!(),
        "live_build_cost_preserves_cpp_rounding_before_handicap",
        || {
            let mut logic = GameLogic::new();
            let mut player = Player::new(0, Team::USA, "P", true);
            player.map_side.handicap_build_cost_generic = 0.9;
            player.add_kind_of_production_cost_change("VEHICLE", -0.1);
            logic.add_player(player);
            let mut template = ThingTemplate::new("ExactRoundingVehicle");
            template.add_kind_of(KindOf::Vehicle);
            logic
                .definitions.templates
                .insert("ExactRoundingVehicle".into(), template);

            // Compiled ThingTemplate.cpp yields (100 * 0.9) * 0.9 = 81.
            // Combining the two factors first incorrectly charges 80.
            assert_eq!(
                logic.modified_build_cost_supplies(0, "ExactRoundingVehicle", 100),
                81
            );
        },
    );
}

#[test]
fn has_radar_honors_disable_proof_through_brownout() {
    isolated_at(
        module_path!(),
        "has_radar_honors_disable_proof_through_brownout",
        || {
            // C++ Player.cpp:3207-3213 — disable-proof van stays up when radar_disabled.
            let mut player = Player::new(0, Team::GLA, "GLA", true);
            player.add_radar(true);
            assert!(player.has_radar());
            assert_eq!(player.disable_proof_radar_count, 1);
            player.disable_radar();
            assert!(
                player.has_radar(),
                "Radar Van DisableProof must survive brownout"
            );
            player.remove_radar(true);
            assert!(!player.has_radar());
            assert_eq!(player.disable_proof_radar_count, 0);
            player.add_radar(false);
            player.disable_radar();
            assert!(
                !player.has_radar(),
                "ordinary CC radar goes dark on brownout"
            );
            player.enable_radar();
            assert!(player.has_radar());
        },
    );
}

#[test]
fn research_payment_completion_and_academy_are_distinct_owned_phases() {
    let mut definition = UpgradeTemplate::new("ReceivingRadar".into());
    let mut ini = game_engine::common::ini::INI::new();
    ini.with_inline_source(
        "ReceivingRadar\nBuildCost=800\nAcademyClassify=ACT_UPGRADE_RADAR\nEnd\n",
        |ini| {
            ini.read_line()?;
            definition.parse_from_ini(ini)
        },
    )
    .unwrap();
    let mut owner = Player::new(0, Team::USA, "same", true);
    let peer = Player::new(0, Team::USA, "same", true);
    owner.resources.supplies = 1000;
    let mut economy = Default::default();
    assert!(owner.queue_upgrade(
        "ReceivingRadar",
        &Resources {
            supplies: 800,
            power: 0
        },
        UpgradeType::Player,
        &mut economy
    ));
    assert_eq!(owner.resources.supplies, 200);
    assert_eq!(owner.statistics.resources_spent(), 0);
    assert_eq!(owner.academy_stats.get_upgrades_purchased(), 0);
    owner.record_upgrade_production_spending(&definition);
    assert_eq!(owner.statistics.resources_spent(), 800);
    assert!(!owner.has_unlocked_upgrade("ReceivingRadar"));
    assert_eq!(owner.academy_stats.get_upgrades_purchased(), 0);
    owner
        .complete_researched_upgrade("ReceivingRadar", UpgradeType::Player);
    assert!(owner.has_unlocked_upgrade("ReceivingRadar"));
    assert_eq!(owner.academy_stats.get_upgrades_purchased(), 0);
    owner.record_upgrade_production_academy(&definition, 73);
    assert_eq!(owner.academy_stats.get_upgrades_purchased(), 1);
    assert!(owner.academy_stats.has_researched_radar());
    assert_eq!(owner.statistics.resources_spent(), 800);
    assert_eq!(peer.statistics.resources_spent(), 0);
    assert_eq!(peer.academy_stats.get_upgrades_purchased(), 0);
    assert!(!peer.academy_stats.has_researched_radar());
}

#[test]
fn cancelled_research_refunds_without_completed_spending_or_academy() {
    let mut owner = Player::new(0, Team::USA, "owner", true);
    owner.resources.supplies = 1000;
    let mut economy = Default::default();
    let cost = Resources {
        supplies: 800,
        power: 0,
    };
    assert!(owner.queue_upgrade(
        "Cancelled",
        &cost,
        UpgradeType::Player,
        &mut economy
    ));
    assert!(owner.cancel_queued_upgrade("Cancelled", &cost, &mut economy));
    assert_eq!(owner.resources.supplies, 1000);
    assert_eq!(owner.statistics.resources_spent(), 0);
    assert_eq!(owner.academy_stats.get_upgrades_purchased(), 0);
    assert!(!owner.cancel_queued_upgrade("Cancelled", &cost, &mut economy));
    assert_eq!(owner.resources.supplies, 1000);
}
