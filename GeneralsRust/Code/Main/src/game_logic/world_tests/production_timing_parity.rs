//! C++-derived timing regressions for Main construction calculations.
use super::super::*;
use super::helpers::*;

#[derive(Clone, Copy)]
struct LowEnergyRates {
    penalty: f32,
    min_speed: f32,
    max_speed: f32,
}

fn admit_energy_rates(logic: &mut GameLogic, rates: LowEnergyRates) {
    let text = format!(
        "GameData\nLowEnergyPenaltyModifier={}\nMinLowEnergyProductionSpeed={}\nMaxLowEnergyProductionSpeed={}\nEnd\n",
        rates.penalty, rates.min_speed, rates.max_speed
    );
    let rules = game_engine::common::ini::ini_game_data::ProductionEnergyRules::default()
        .overlay_ini_text(&text)
        .unwrap();
    logic.admit_production_energy_base(rules);
}

#[test]
fn empty_production_queues_preserve_object_observations() {
    let mut world = GameLogic::new();
    ensure_test_player_for_team(&mut world, Team::USA);
    ensure_test_barracks_template(&mut world);
    ensure_test_infantry_template(&mut world);
    let producer = world
        .create_object_for_player("TestBarracks", 0, glam::Vec3::ZERO)
        .expect("empty barracks");
    world
        .create_object_for_player("TestInfantry", 0, glam::Vec3::X * 50.0)
        .expect("non-producer");
    let building = world
        .host_object(producer)
        .unwrap()
        .work.building_data
        .as_ref()
        .unwrap();
    assert!(building.production_queue.is_empty());

    let before = world.objects.read().mutation_count();
    world.update_production(1.0 / 30.0);
    let after = world.objects.read().mutation_count();
    assert_eq!(after, before);
}

#[test]
fn unmapped_dozer_hp_gain_uses_energy_adjusted_build_time_frames() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "unmapped_dozer_hp_gain_uses_energy_adjusted_build_time_frames",
        || {
            let rates = LowEnergyRates {
                penalty: 1.0,
                min_speed: 0.5,
                max_speed: 0.8,
            };

            let mut logic = GameLogic::new();
            admit_energy_rates(&mut logic, rates);
            ensure_test_structure_template(&mut logic);
            ensure_test_dozer_template(&mut logic);
            ensure_test_player_for_team(&mut logic, Team::USA);

            let sid = logic
                .create_object_under_construction("TestBuilding", Team::USA, glam::Vec3::ZERO)
                .expect("scaffold").expect("ObjectId");
            if let Some(site) = logic.host_object_mut(sid) {
                site.template_mut().construction.build_time = 10.0; // 300 authored frames
                site.work.construction.percent = 0.0;
            }
            let did = logic
                .create_object("TestDozer", Team::USA, glam::Vec3::new(2.0, 0.0, 0.0))
                .expect("dozer");
            assert_eq!(logic.resume_construction(&[did], sid).expect("result"), true);

            let before = logic.host_object(sid).expect("site before").clone();
            let configured_power_factor = logic.production_power_factor_for_player(0);

            // Main host-authoritative production path; one elapsed second is 30 logic frames.
            let _ = logic.update_construction(&[sid], 1.0);
            let after = logic.host_object(sid).expect("site after");
            let progress = after.work.construction.percent - before.work.construction.percent;
            let health_gain = after.active_body_ledger.health.current - before.active_body_ledger.health.current;
            assert_eq!(
                configured_power_factor,
                0.5,
                "empty grid is half speed"
            );

            // C++ calcTimeToBuild divides 300 authored frames by the 0.5 low-power
            // rate, then DozerAIUpdate uses that same 600-frame count for both values.
            // Thus each construction percentage point adds the same fraction of max HP.
            let expected_hp_gain = before.active_body_ledger.health.maximum * progress;
            assert!(
                (health_gain - expected_hp_gain).abs() < 0.05,
                "C++ uses the energy-adjusted 600-frame duration for percent and HP; progress={progress}, HP gain={health_gain}, expected={expected_hp_gain}"
            );
        },
    );
}

#[test]
fn dozer_tick_truncates_handicap_before_player_template_modifier() {
    use game_engine::common::rts::player_template::{PlayerTemplate, PlayerTemplateStore};

    // The world owns its PlayerTemplate catalog (GameEngine.cpp:428 loads it
    // before NewGame); the exact test template is an admitted definition.
    let mut player_template = PlayerTemplate::new("TimingRegressionGeneral".to_string());
    player_template.side = "America".into();
    player_template.base_side = "America".into();
    player_template
        .production_time_changes
        .insert("TestBuilding".into(), -0.05);
    let mut definitions = PlayerTemplateStore::new_owned();
    definitions.add_template(player_template);

    let mut logic = GameLogic::new();
    // A live session runs past frame 0 (the Dozer machine picks its request next update).
    logic.timing.frame = 10;
    admit_retail_production_energy_rules(&mut logic);
    logic.admit_player_template_definitions(definitions).unwrap();
    // Authored dozer content: the Dozer machine is the only builder.
    ensure_admitted_dozer_content(&mut logic).expect("authored dozer content admits");
    logic
        .roster.players
        .get_mut(&0)
        .expect("player")
        .map_side
        .handicap_build_time_buildings = 0.95;
    super::helpers::add_completed_power_plant(&mut logic, 0);
    let selected = logic
        .player_template_identity_from_name("TimingRegressionGeneral")
        .expect("exact timing test PlayerTemplate");
    assert!(logic.bind_player_template_identity(0, selected));

    let sid = logic
        .create_object_under_construction("TestBuilding", Team::USA, glam::Vec3::ZERO)
        .expect("scaffold").expect("ObjectId");
    if let Some(site) = logic.host_object_mut(sid) {
        site.template_mut().construction.build_time = 0.3; // C++ Int(0.3 * 30) = 9 frames
        site.work.construction.percent = 0.0;
    }
    let did = logic
        .create_object_for_player("TestDozer", 0, glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("dozer");
    assert_eq!(logic.resume_construction(&[did], sid).expect("result"), true);

    // C++ assigns to Int after each modifier: 9 * 0.95 = 8, then
    // 8 * 0.95 = 7. One actual Main construction frame is therefore 1/7.
    // The builder walks to its dock, then its Dozer machine runs one BUILD frame.
    // The builder walks to its dock; its Dozer machine runs the first BUILD
    // frame there, which is the first non-zero progress.
    let builder = logic.host_object(sid).and_then(|o| o.work.construction.builder_id).expect("builder");
    let mut progress = 0.0;
    for _ in 0..300 {
        advance_logic_frames(&mut logic, 1);
        progress = logic.host_object(sid).expect("site").work.construction.percent;
        if progress > 0.0 {
            break;
        }
    }
    assert!(
        (progress - (1.0 / 7.0)).abs() < 1e-5,
        "Main dozer build tick must use C++ staged frame count 9 -> 8 -> 7; expected 1/7, got {progress}: {}",
        super::helpers::dozer_site_state(&logic, builder, sid)
    );
}

#[test]
fn low_power_duration_truncates_cpp_non_divisible_frame_count() {
    // C++ Int(buildTime / penaltyRate): 7 authored frames / 0.8 = 8.75,
    // assigned back to Int as 8 before DozerAIUpdate derives either rate.
    assert_eq!(generals_sim::production::build_cost::build_frames_at_power(7, 0.8), 8);
    // C++ only clamps a non-positive rate to 0.01; valid positive rates below
    // that threshold remain effective.
    assert_eq!(generals_sim::production::build_cost::build_frames_at_power(7, 0.005), 1400);
    assert_eq!(generals_sim::production::build_cost::build_frames_at_power(7, 0.0), 700);
}

#[test]
fn authored_build_frame_modifiers_keep_each_cpp_integer_boundary() {
    let cases = [
        // 9 * 0.95 = 8.55 -> 8; 8 * 0.95 = 7.6 -> 7.
        (0.3, 0.95, 0.95, 7),
        // 62 * 1.25 = 77.5 -> 77.
        (2.099, 1.0, 1.25, 77),
        // 150 * 1.5 = 225; 225 * 1.25 = 281.25 -> 281.
        (5.0, 1.5, 1.25, 281),
    ];

    for (seconds, handicap, player_template, cpp_frames) in cases {
        assert_eq!(
            generals_sim::production::build_cost::authored_build_frames(seconds, handicap, player_template,),
            cpp_frames,
            "C++ staged conversion for {seconds}s × {handicap} × {player_template}"
        );
    }
}

#[test]
fn main_power_factors_follow_configured_bounds_and_cpp_order() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "main_power_factors_follow_configured_bounds_and_cpp_order",
        || {
            let cases = [
                // Low-power Min drives the factor below 0.01; CPP float division
                // yields 14999.999... and Int truncates to 14999.
                (
                    LowEnergyRates {
                        penalty: 1.0,
                        min_speed: 0.002,
                        max_speed: 0.005,
                    },
                    0,
                    10,
                    0.002,
                    14_999,
                ),
                // Zero fields stay authoritative, then CPP applies penaltyRate=0.01.
                (
                    LowEnergyRates {
                        penalty: 0.0,
                        min_speed: 0.0,
                        max_speed: 0.0,
                    },
                    0,
                    10,
                    0.01,
                    3_000,
                ),
                // Below-full-power applies Max after Min.
                (
                    LowEnergyRates {
                        penalty: 1.0,
                        min_speed: 0.8,
                        max_speed: 0.2,
                    },
                    0,
                    10,
                    0.2,
                    150,
                ),
                // Full power still applies Min, but does not apply Max.
                (
                    LowEnergyRates {
                        penalty: 1.0,
                        min_speed: 1.5,
                        max_speed: 0.8,
                    },
                    10,
                    10,
                    1.5,
                    20,
                ),
            ];

            for (rates, power_produced, power_consumed, expected_factor, expected_frames) in cases {
                let mut logic = GameLogic::new();
                admit_energy_rates(&mut logic, rates);
                ensure_test_player_for_team(&mut logic, Team::USA);
                if let Some(player) = logic.roster.players.get_mut(&0) {
                    player.power_produced = power_produced;
                    player.power_consumed = power_consumed;
                }
                let configured_factor = logic.production_power_factor_for_player(0);
                assert_eq!(configured_factor, expected_factor);
                let mut building = BuildingData::new(BuildingType::Barracks);
                building.push_authorized_unit("TestUnit".into(), 1, 1.0, Resources::default());
                building.production_queue[0].construction_frames = expected_frames - 2;
                assert!(building.update_production(1.0 / 30.0, configured_factor).is_none());
                assert!(building.update_production(1.0 / 30.0, configured_factor).is_some());
            }
        },
    );
}

// Actual definition worker -> Main PlayerTemplate identity -> charged queue ->
// completion -> Object creation. Process isolation protects the existing
// immutable Common store without a new fixture mutex or namespace publication.
#[cfg(test)]
thread_local! {
    static WORKER_DEFINITIONS: std::cell::RefCell<
        Option<game_engine::common::rts::player_template::PlayerTemplateStore>,
    > = const { std::cell::RefCell::new(None) };
}

#[cfg(not(target_arch = "wasm32"))]
fn worker_production_definition() -> game_engine::common::rts::player_template::PlayerTemplate {
    use game_engine::common::ini::INI;
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::rts::player_template::get_player_template_store;
    NameKeyGenerator::reset();
    let driving_key = NameKeyGenerator::name_to_key("TestInfantry");
    crate::skirmish_config::lobby_definition_tests::admit_slot_definitions();
    // Worker thread owns its own CommonServices (separate NameKey namespace +
    // INI stores) so the INI parse is isolated from Main's driving namespace.
    let (template, foreign, worker_key) = std::thread::spawn(|| {
        let worker_services =
            std::sync::Arc::new(game_engine::common::common_services::CommonServices::new());
        game_engine::common::common_services::with_common_services(&worker_services, || {
        for index in 0..1_000 {
            NameKeyGenerator::name_to_key(&format!("main_worker_padding_{index}"));
        }
        let mut ini = INI::new();
        ini.with_inline_source(
            "PlayerTemplate Owner48WorkerGeneral\n Side = America\n BaseSide = America\n StartMoney = 1000\n\
             ProductionCostChange = TestInfantry -10%\n ProductionCostChange = TestInfantry -20%\n\
             ProductionTimeChange = TestInfantry 50%\n ProductionTimeChange = TestInfantry 25%\n\
             ProductionVeterancyLevel = TestInfantry VETERAN\n ProductionVeterancyLevel = TestInfantry ELITE\n\
             ProductionCostChange = testinfantry -50%\n ProductionTimeChange = testinfantry -50%\n\
             ProductionVeterancyLevel = testinfantry HEROIC\nEnd\n\
             PlayerTemplate Owner48ForeignGeneral\n Side = America\n BaseSide = America\n StartMoney = 1000\n\
             ProductionCostChange = TestInfantry 50%\n ProductionTimeChange = TestInfantry 50%\n\
             ProductionVeterancyLevel = TestInfantry VETERAN\nEnd\n",
            |ini| ini.parse_current_file(),
        ).unwrap();
        let store = get_player_template_store();
        let template = store.find_template("Owner48WorkerGeneral").unwrap().clone();
        let foreign = store.find_template("Owner48ForeignGeneral").unwrap().clone();
        drop(store);
        (template, foreign, NameKeyGenerator::name_to_key("TestInfantry"))
        })
    }).join().unwrap();
    assert_ne!(
        worker_key, driving_key,
        "actual INI parse and Main consumption use different namespaces"
    );
    // Hand the worker-parsed records (keys from the worker namespace) to
    // each production_world as application definitions; Main resolves them
    // by exact authored name in the world's own CommonServices.
    let mut definitions = game_engine::common::rts::player_template::PlayerTemplateStore::new_owned();
    definitions.add_template(template.clone());
    definitions.add_template(foreign);
    WORKER_DEFINITIONS.with(|slot| *slot.borrow_mut() = Some(definitions));
    template
}

#[cfg(not(target_arch = "wasm32"))]
fn admit_production_fixture_content(world: &mut GameLogic) {
    // Receiving Object definitions are map/content input, not reconstructed
    // from the saved live roster or a foreign application's ThingFactory.
    world.admit_receiving_module_content(crate::assets::ReceivingObjectContent::from_sources([(
        "production-timing.ini".into(),
        "Object TestBarracks\nKindOf = STRUCTURE FS_BARRACKS SELECTABLE\nBuildCost = 600\nBody = ActiveBody BarracksBody\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nBehavior = ProductionUpdate FixtureProduction\nEnd\nEnd\nObject TestInfantry\nKindOf = INFANTRY SELECTABLE SCORE\nBuildCost = 101\nBuildTime = 2.099\nTransportSlotCount = 1\nBody = ActiveBody InfantryBody\nMaxHealth = 80\nInitialHealth = 80\nEnd\nEnd\n".into(),
    )]).unwrap()).unwrap();
}

#[cfg(not(target_arch = "wasm32"))]
fn production_restore_receiver(source: &GameLogic) -> GameLogic {
    let mut receiving = GameLogic::new();
    admit_production_fixture_content(&mut receiving);
    // Application PlayerTemplate definitions are content input too.
    if let Some(definitions) = source.definitions.player_setup.player_template_definitions.clone() {
        receiving.admit_player_template_definitions(definitions).unwrap();
    }
    // Admit the same authored default-team definitions in original order.
    // Restore still owns runtime players, their identities, queues and wallet.
    let mut ids: Vec<_> = source.roster.players.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        receiving.add_player(source.roster.players[&id].clone());
    }
    receiving.clear_all_players();
    assert!(receiving.roster.players.is_empty());
    // Preserve each case's explicit definition changes, including deliberate
    // missing-unit and same-name Object/Upgrade collision controls below.
    receiving.definitions.templates = source.definitions.templates.clone();
    receiving
}

#[cfg(not(target_arch = "wasm32"))]
fn production_world(identity: &str) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    admit_production_fixture_content(&mut world);
    {
        let template = world.definitions.templates.get_mut("TestInfantry").unwrap();
        template.construction.build_cost.supplies = 101;
        template.construction.build_time = 2.099;
    }
    if let Some(definitions) = WORKER_DEFINITIONS.with(|slot| slot.borrow().clone()) {
        world.admit_player_template_definitions(definitions).unwrap();
    }
    world.add_player(Player::new(0, Team::USA, "production owner", true));
    let selected = world.player_template_identity_from_name(identity).unwrap();
    assert!(world.bind_player_template_identity(0, selected));
    world.roster.players.get_mut(&0).unwrap().power_produced = 10;
    let producer = world
        .create_object_for_player("TestBarracks", 0, glam::Vec3::ZERO)
        .unwrap();
    assert!(world.host_object(producer).unwrap().work.building_data.is_some());
    (world, producer)
}

#[cfg(not(target_arch = "wasm32"))]
fn authored_production_module_world(module_body: &str) -> (GameLogic, ObjectId) {
    let source = format!(
        "Object TestBarracks\nKindOf = STRUCTURE FS_BARRACKS SELECTABLE\nBuildCost = 600\nBody = ActiveBody BarracksBody\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nBehavior = ProductionUpdate FixtureProduction\n{module_body}\nEnd\nEnd\nObject TestInfantry\nKindOf = INFANTRY SELECTABLE SCORE\nBuildCost = 100\nBuildTime = 0.1\nBody = ActiveBody InfantryBody\nMaxHealth = 80\nInitialHealth = 80\nEnd\nEnd\n"
    );
    let mut world = GameLogic::new();
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "authored-production-module.ini".into(),
                source,
            )])
            .unwrap(),
        )
        .unwrap();
    let mut player = Player::new(0, Team::USA, "production owner", true);
    player.resources.supplies = 10_000;
    player.power_produced = 10;
    world.add_player(player);
    let producer = world
        .create_object_for_player("TestBarracks", 0, glam::Vec3::ZERO)
        .unwrap();
    assert!(world.host_object(producer).unwrap().work.building_data.is_some());
    (world, producer)
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn authored_max_queue_entries_gates_unit_admission() {
    // C++ ProductionUpdate.cpp:229-230 compares m_productionCount with the
    // producer module's authored MaxQueueEntries (INI parse at :110-114),
    // not with the constructor default after an override is present.
    let (mut world, producer) = authored_production_module_world(" MaxQueueEntries = 1");
    assert!(world.enqueue_production(producer, "TestInfantry".into()));
    assert!(!world.enqueue_production(producer, "TestInfantry".into()));
    let building = world
        .host_object(producer)
        .unwrap()
        .work.building_data
        .as_ref()
        .unwrap();
    assert_eq!(building.production_queue.len(), 1);
    assert!(
        world.producer_upgrade_queue_is_full(producer),
        "m_productionCount is shared by unit and upgrade admission in C++"
    );
    assert_eq!(
        world.roster.players[&0].effective_supplies(),
        9_900,
        "the rejected second click must not charge another 100"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn authored_quantity_modifier_releases_the_authored_batch() {
    // C++ ProductionUpdate.cpp:415-425 resolves the producer's authored
    // QuantityModifier row as a template and stores that quantity on the
    // production entry; completion releases the remaining batch (:722-854).
    let (mut world, producer) = authored_production_module_world(" QuantityModifier = TestInfantry 3\n QuantityModifier = TestInfantry 9");
    assert!(world.enqueue_production(producer, "TestInfantry".into()));
    {
        let building = world
            .host_object(producer)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap();
        assert_eq!(building.production_queue.len(), 1);
        assert_eq!(building.production_queue[0].quantity_total, 3);
        assert_eq!(building.production_queue[0].quantity_produced, 0);
    }
    assert_eq!(
        world.roster.players[&0].effective_supplies(),
        9_900,
        "C++ charges calcCostToBuild once per queue entry, not once per batch member"
    );

    // BuildTime 0.1s is exactly three 30Hz production frames.
    for _ in 0..3 {
        world.update_production(1.0 / 30.0);
    }
    assert!(
        world
            .host_object(producer)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .production_queue
            .is_empty()
    );
    assert_eq!(
        world
            .objects
            .registered_values()
            .filter(|object| object.identity.template_name == "TestInfantry")
            .count(),
        3
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn queued_production_frames(world: &GameLogic, producer: ObjectId) -> u32 {
    let item = &world
        .host_object(producer)
        .unwrap()
        .work.building_data
        .as_ref()
        .unwrap()
        .production_queue[0];
    generals_sim::production::production_total_logic_frames(item.total_time, false, 1.0)
}

#[cfg(not(target_arch = "wasm32"))]
fn finish_worker_production(world: &mut GameLogic, producer: ObjectId, already_elapsed: u32) {
    for _ in already_elapsed..76 {
        world.update_production(1.0 / 30.0);
        assert_eq!(
            world
                .host_object(producer)
                .unwrap()
                .work.building_data
                .as_ref()
                .unwrap()
                .production_queue
                .len(),
            1
        );
        assert!(
            !world
                .objects
                .registered_values()
                .any(|object| object.identity.template_name == "TestInfantry")
        );
    }
    assert_eq!(
        world
            .host_object(producer)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .production_queue[0]
            .construction_frames,
        76
    );
    world.update_production(1.0 / 30.0);
    assert!(
        world
            .host_object(producer)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .production_queue
            .is_empty()
    );
    let produced = world
        .objects
        .registered_values()
        .find(|object| object.identity.template_name == "TestInfantry")
        .expect("real Main completion creates the unit at frame77");
    assert_eq!(produced.owner_player_id, Some(0));
    assert_eq!(
        produced.veterancy.experience.level,
        VeterancyLevel::Elite,
        "real Object creation consumes the worker's exact General rank"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn worker_modifier_handoff_charges_ticks_and_spawns_through_main_production() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "worker_modifier_handoff_charges_ticks_and_spawns_through_main_production",
        || {
            let definition = worker_production_definition();
            let (mut world, producer) = production_world("Owner48WorkerGeneral");
            // GameLogic core Player reads RankInfo from World services.
            gamelogic::system::engine_stores::with_world_services(&world.services.world_services, || {
                let mut core = gamelogic::player::Player::new(0);
                core.init(std::sync::Arc::new(
                    gamelogic::player::PlayerTemplate::from_common(&definition),
                ));
                assert_eq!(
                    core.get_production_cost_change_percent("TestInfantry"),
                    -0.20
                );
                assert_eq!(
                    core.get_production_time_change_percent("TestInfantry"),
                    0.25
                );
                assert_eq!(
                    core.get_production_veterancy_level("TestInfantry"),
                    generals_sim::object::VeterancyLevel::Elite
                );
            });
            assert_eq!(
                world.modified_build_cost_supplies(0, "testinfantry", 101),
                50
            );
            assert_eq!(
                world.modified_build_cost_supplies(0, "TESTINFANTRY", 101),
                101,
                "case-different missing name defaults"
            );
            assert_eq!(
                world.modified_build_cost_supplies(0, "MissingInfantry", 101),
                101
            );
            assert_eq!(
                world.player_template_production_veterancy(0, "TESTINFANTRY"),
                Some(VeterancyLevel::Rookie)
            );
            let before = world.roster.players[&0].effective_supplies();
            assert!(world.enqueue_production(producer, "TestInfantry".into()));
            assert_eq!(
                world.roster.players[&0].effective_supplies(),
                before - 80,
                "C++ Int(101 * 0.8)"
            );
            assert_eq!(
                world
                    .host_object(producer)
                    .unwrap()
                    .work.building_data
                    .as_ref()
                    .unwrap()
                    .production_queue[0]
                    .cost
                    .supplies,
                80
            );
            assert_eq!(
                queued_production_frames(&world, producer),
                77,
                "C++ Int(Int(2.099 * 30) * 1.25)"
            );
            finish_worker_production(&mut world, producer, 0);
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn worker_modifier_save_restore_and_foreign_reset_keep_exact_identity() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "worker_modifier_save_restore_and_foreign_reset_keep_exact_identity",
        || {
            use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
            worker_production_definition();
            let (mut source, producer) = production_world("Owner48WorkerGeneral");
            let produced = source
                .create_object_for_player("TestInfantry", 0, glam::Vec3::new(25.0, 0.0, 0.0))
                .unwrap();
            assert_eq!(
                source.host_object(produced).unwrap().veterancy.experience.level,
                VeterancyLevel::Elite
            );
            source.roster.players.get_mut(&0).unwrap().resources.supplies = 13;
            let retained_identity = source.player_template_identity(0).unwrap().clone();
            let (mut foreign, foreign_producer) = production_world("Owner48ForeignGeneral");
            assert_eq!(
                foreign_producer, producer,
                "different sessions intentionally share ObjectId"
            );
            assert!(foreign.enqueue_production(foreign_producer, "TestInfantry".into()));
            assert_eq!(
                foreign
                    .host_object(foreign_producer)
                    .unwrap()
                    .work.building_data
                    .as_ref()
                    .unwrap()
                    .production_queue[0]
                    .cost
                    .supplies,
                151
            );
            assert_eq!(queued_production_frames(&foreign, foreign_producer), 93);
            foreign.reset();
            drop(foreign);
            assert_eq!(
                source.player_template_identity(0).unwrap().template_name,
                retained_identity.template_name
            );
            assert_eq!(
                source.modified_build_cost_supplies(0, "TestInfantry", 101),
                80
            );
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            assert_eq!(snapshot.player_template_bindings.len(), 1);
            assert_eq!(
                snapshot.player_template_bindings[0].template_name,
                "Owner48WorkerGeneral"
            );
            let encoded = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
            let mut restored = production_restore_receiver(&source);
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            let identity = restored.player_template_identity(0).unwrap();
            assert_eq!(identity.template_name, retained_identity.template_name);
            assert_eq!(
                identity.template_index,
                Some(snapshot.player_template_bindings[0].template_index)
            );
            assert_eq!(
                restored.roster.players[&0].effective_supplies(),
                13,
                "restoring identity does not rerun PlayerTemplate starting cash"
            );
            assert_eq!(
                restored.host_object(produced).unwrap().veterancy.experience.level,
                VeterancyLevel::Elite
            );
            // This fixture checks saved identity followed by a NEW queue. The
            // independent in-flight duration restore gap is hq-0tat5.
            restored.roster.players.get_mut(&0).unwrap().resources.supplies = 1000;
            assert!(restored.enqueue_production(producer, "TestInfantry".into()));
            assert_eq!(restored.roster.players[&0].effective_supplies(), 920);
            assert_eq!(queued_production_frames(&restored, producer), 77);
            source.reset();
            assert!(
                source.player_template_identity(0).is_none(),
                "reset removes old per-player binding"
            );
            assert_eq!(
                restored.modified_build_cost_supplies(0, "TestInfantry", 101),
                80
            );
        },
    );
}

// Queue duration is derived from the restored owning player rather
// than adding another duration field to the historical queue record.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn queued_duration_restore_continues_general_queue_at_cpp_frame77() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_duration_restore_continues_general_queue_at_cpp_frame77",
        || {
            use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
            worker_production_definition();
            let (mut source, producer) = production_world("Owner48WorkerGeneral");
            assert!(source.enqueue_production(producer, "TestInfantry".into()));
            for _ in 0..9 {
                source.update_production(1.0 / 30.0);
            }
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let bytes = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
            let mut restored = production_restore_receiver(&source);
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            assert_eq!(
                restored.player_template_identity(0).unwrap().template_name,
                "Owner48WorkerGeneral"
            );
            assert_eq!(
                restored.roster.players[&0].effective_supplies(),
                source.roster.players[&0].effective_supplies()
            );
            assert_eq!(queued_production_frames(&restored, producer), 77);
            let queue = &restored
                .host_object(producer)
                .unwrap()
                .work.building_data
                .as_ref()
                .unwrap()
                .production_queue;
            assert_eq!(queue[0].construction_frames, 9);
            assert_eq!(queue[0].cost.supplies, 80);
            // This bounded timing witness operates both sessions at full
            // power. Energy reconstruction is a separate acceptance contract.
            restored.roster.players.get_mut(&0).unwrap().power_produced = 10;
            let (mut foreign, foreign_producer) = production_world("Owner48ForeignGeneral");
            assert_eq!(foreign_producer, producer);
            assert!(foreign.enqueue_production(foreign_producer, "TestInfantry".into()));
            assert_eq!(queued_production_frames(&foreign, foreign_producer), 93);
            foreign.reset();
            drop(foreign);
            finish_worker_production(&mut source, producer, 9);
            finish_worker_production(&mut restored, producer, 9);
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn queued_duration_restore_keeps_upgrade_authored_frames_without_general_or_power() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_duration_restore_keeps_upgrade_authored_frames_without_general_or_power",
        || {
            use crate::game_logic::host_upgrade_rules::register_test_upgrade;
            use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
            const UPGRADE: &str = "Upgrade_Owner48Timing";
            worker_production_definition();
            let mut ini = game_engine::common::ini::INI::new();
            ini.with_inline_source("PlayerTemplate Owner48WorkerGeneral\n ProductionTimeChange = Upgrade_Owner48Timing 100%\nEnd\n",
                |ini| ini.parse_current_file()).unwrap();
            let (mut source, producer) = production_world("Owner48WorkerGeneral");
            register_test_upgrade(&mut source, UPGRADE, "PLAYER", 40, 3);
            let cost = Resources {
                supplies: 40,
                power: 0,
            };
            assert!({
                let (player, economy_events) = source.player_and_economy_events_mut(0).unwrap();
                player.queue_upgrade(
                    UPGRADE,
                    &cost,
                    game_engine::common::system::upgrade::UpgradeType::Player,
                    economy_events,
                )
            });
            let authored_time = source.upgrade_research_time_secs(UPGRADE);
            assert!(
                source
                    .host_object_mut(producer)
                    .unwrap()
                    .work.building_data
                    .as_mut()
                    .unwrap()
                    .add_upgrade_to_queue(UPGRADE.into(), authored_time, cost)
            );
            for _ in 0..9 {
                source.update_production(1.0 / 30.0);
            }
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let bytes = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
            let mut restored = production_restore_receiver(&source);
            register_test_upgrade(&mut restored, UPGRADE, "PLAYER", 40, 3);
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            let queue = &restored
                .host_object(producer)
                .unwrap()
                .work.building_data
                .as_ref()
                .unwrap()
                .production_queue;
            assert!(queue[0].is_upgrade());
            assert_eq!(queue[0].construction_frames, 9);
            assert_eq!(queue[0].cost.supplies, 40);
            assert_eq!(queue[0].total_time, 3.0);
            assert_eq!(
                generals_sim::production::production_total_logic_frames(
                    queue[0].total_time,
                    true,
                    0.5
                ),
                90
            );
            for world in [&mut source, &mut restored] {
                // Release UpgradeTemplate::calcTimeToBuild is independent of
                // energy and exact ThingTemplate General time entries.
                world.roster.players.get_mut(&0).unwrap().power_produced = 0;
                for _ in 9..89 {
                    world.update_production(1.0 / 30.0);
                    assert!(world.roster.players[&0].has_queued_upgrade(UPGRADE));
                    assert!(!world.roster.players[&0].has_unlocked_upgrade(UPGRADE));
                }
                assert_eq!(
                    world
                        .host_object(producer)
                        .unwrap()
                        .work.building_data
                        .as_ref()
                        .unwrap()
                        .production_queue[0]
                        .construction_frames,
                    89
                );
                world.update_production(1.0 / 30.0);
                assert!(
                    world
                        .host_object(producer)
                        .unwrap()
                        .work.building_data
                        .as_ref()
                        .unwrap()
                        .production_queue
                        .is_empty()
                );
                assert!(!world.roster.players[&0].has_queued_upgrade(UPGRADE));
                assert!(world.roster.players[&0].has_unlocked_upgrade(UPGRADE));
            }
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn queued_duration_restore_accepts_retained_inactive_controlling_player() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_duration_restore_accepts_retained_inactive_controlling_player",
        || {
            use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
            worker_production_definition();
            let (mut source, producer) = production_world("Owner48WorkerGeneral");
            assert!(source.enqueue_production(producer, "TestInfantry".into()));
            for _ in 0..9 {
                source.update_production(1.0 / 30.0);
            }
            source.roster.players.get_mut(&0).unwrap().is_alive = false;
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            assert!(
                !snapshot
                    .players
                    .iter()
                    .find(|player| player.id == 0)
                    .unwrap()
                    .is_active
            );
            for explicit_owner in [true, false] {
                let mut saved = builder.create_world_snapshot(&source).unwrap();
                if !explicit_owner {
                    saved
                        .objects
                        .get_mut(&producer)
                        .unwrap()
                        .owner_player_id = None;
                }
                let bytes = generals_save::codec::encode(&saved).unwrap();
                let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
                let mut restored = production_restore_receiver(&source);
                builder
                    .restore_from_snapshot(&decoded, &mut restored)
                    .unwrap();
                assert!(!restored.roster.players[&0].is_alive);
                assert_eq!(
                    restored.player_template_identity(0).unwrap().template_name,
                    "Owner48WorkerGeneral"
                );
                assert_eq!(queued_production_frames(&restored, producer), 77);
                let queue = &restored
                    .host_object(producer)
                    .unwrap()
                    .work.building_data
                    .as_ref()
                    .unwrap()
                    .production_queue;
                assert_eq!(queue[0].construction_frames, 9);
                assert_eq!(queue[0].cost.supplies, 80);
                assert_eq!(restored.roster.players[&0].effective_supplies(), 920);
                // This verifies saved references and continuation state, not
                // whether an inactive player may resume production live.
            }
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn queued_duration_restore_rejects_definition_synthesized_by_earlier_live_unit() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_duration_restore_rejects_definition_synthesized_by_earlier_live_unit",
        || {
            use crate::save_load::SnapshotBuilder;
            worker_production_definition();
            let (mut source, _) = production_world("Owner48WorkerGeneral");
            let existing_unit = source
                .create_object_for_player("TestInfantry", 0, glam::Vec3::new(10.0, 0.0, 0.0))
                .unwrap();
            let producer = source
                .create_object_for_player("TestBarracks", 0, glam::Vec3::new(20.0, 0.0, 0.0))
                .unwrap();
            assert!(
                existing_unit < producer,
                "the live unit restores before the queued producer"
            );
            assert!(source.enqueue_production(producer, "TestInfantry".into()));
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let mut restored = production_restore_receiver(&source);
            restored.definitions.templates.remove("TestInfantry");
            let error = builder
                .restore_from_snapshot(&snapshot, &mut restored)
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("Queued production template 'TestInfantry'"),
                "{error}"
            );
            assert!(
                !restored.definitions.templates.contains_key("TestInfantry"),
                "missing queue content is detected before synthesizing object templates"
            );
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn queued_duration_restore_rejects_missing_unit_definition_and_stale_or_ambiguous_owner() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_duration_restore_rejects_missing_unit_definition_and_stale_or_ambiguous_owner",
        || {
            use crate::save_load::SnapshotBuilder;
            worker_production_definition();
            let (mut source, producer) = production_world("Owner48WorkerGeneral");
            assert!(source.enqueue_production(producer, "TestInfantry".into()));
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let mut missing = production_restore_receiver(&source);
            missing.definitions.templates.remove("TestInfantry");
            let error = builder
                .restore_from_snapshot(&snapshot, &mut missing)
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("Queued production template 'TestInfantry'"),
                "{error}"
            );
            let mut stale_snapshot = builder.create_world_snapshot(&source).unwrap();
            stale_snapshot
                .objects
                .get_mut(&producer)
                .unwrap()
                .owner_player_id = Some(99);
            let mut stale = production_restore_receiver(&source);
            let error = builder
                .restore_from_snapshot(&stale_snapshot, &mut stale)
                .unwrap_err()
                .to_string();
            assert!(error.contains("no valid controlling player"), "{error}");
            source.add_player(Player::new(1, Team::USA, "same faction other owner", false));
            source.roster.players.get_mut(&1).unwrap().is_alive = false;
            let mut ambiguous_snapshot = builder.create_world_snapshot(&source).unwrap();
            ambiguous_snapshot
                .objects
                .get_mut(&producer)
                .unwrap()
                .owner_player_id = None;
            let mut ambiguous = production_restore_receiver(&source);
            let error = builder
                .restore_from_snapshot(&ambiguous_snapshot, &mut ambiguous)
                .unwrap_err()
                .to_string();
            assert!(error.contains("no valid controlling player"), "{error}");
        },
    );
}

// Saved names resolve in the receiving world's catalog.
// The real owned INI parser supplies authored seconds; these bounded restore
// witnesses do not claim that the command/automatic-AI admission fallbacks
// already preserve every zero/fractional rule (that remains hq-ax77l).
#[cfg(not(target_arch = "wasm32"))]
fn register_upgrade_restore_rule(
    world: &mut GameLogic,
    name: &str,
    kind: &str,
    cost: u32,
    seconds: f32,
) {
    let mut source =
        format!("Upgrade {name}\nType = {kind}\nBuildCost = {cost}\nBuildTime = {seconds}\nEnd\n");
    let center = &mut world.definitions.map_definitions.upgrade_definitions;
    let mut ini = game_engine::common::ini::INI::new();
    ini.with_inline_source(&source, |ini| {
        ini.read_line()?;
        center.parse_upgrade_definition(ini)
    })
    .expect("actual candidate-owned Upgrade INI parser");
    world.definitions.map_definitions.upgrade_definition_base = world.definitions.map_definitions.upgrade_definitions.clone();
}

#[cfg(not(target_arch = "wasm32"))]
fn queue_upgrade_restore_rule(world: &mut GameLogic, producer: ObjectId, name: &str) -> u32 {
    let definition = world.upgrade_template(name).unwrap();
    let before = world.roster.players[&0].effective_supplies();
    let cost = Resources {
        supplies: definition.get_cost().try_into().unwrap(),
        power: 0,
    };
    assert!({
        let (player, economy_events) = world.player_and_economy_events_mut(0).unwrap();
        player.queue_upgrade(name, &cost, definition.get_upgrade_type(), economy_events)
    });
    assert!(
        world
            .host_object_mut(producer)
            .unwrap()
            .work.building_data
            .as_mut()
            .unwrap()
            .add_upgrade_to_queue(name.into(), definition.get_build_time(), cost)
    );
    assert_eq!(
        world.roster.players[&0].effective_supplies(),
        before - cost.supplies
    );
    before
}

#[cfg(not(target_arch = "wasm32"))]
fn upgrade_restore_head(world: &GameLogic, producer: ObjectId) -> &ProductionItem {
    &world
        .host_object(producer)
        .unwrap()
        .work.building_data
        .as_ref()
        .unwrap()
        .production_queue[0]
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn queued_upgrade_restore_rejects_missing_definition_from_foreign_catalog() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_upgrade_restore_rejects_missing_definition_from_foreign_catalog",
        || {
            use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
            const NAME: &str = "Upgrade_Owner50MissingDefinition";
            worker_production_definition();
            let (mut live, producer) = production_world("Owner48WorkerGeneral");
            register_upgrade_restore_rule(&mut live, NAME, "PLAYER", 37, 1.25);
            queue_upgrade_restore_rule(&mut live, producer, NAME);
            for _ in 0..7 {
                live.update_production(1.0 / 30.0);
            }
            let wallet = live.roster.players[&0].effective_supplies();
            let builder = SnapshotBuilder::new();
            let saved = builder.create_world_snapshot(&live).unwrap();
            let bytes = generals_save::codec::encode(&saved).unwrap();
            let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
            let (mut foreign, foreign_producer) = production_world("Owner48ForeignGeneral");
            assert_eq!(foreign_producer, producer);
            register_upgrade_restore_rule(&mut foreign, NAME, "OBJECT", 911, 9.75);
            for case_only in [false, true] {
                let mut candidate = production_restore_receiver(&live);
                if case_only {
                    register_upgrade_restore_rule(
                        &mut candidate,
                        &NAME.to_ascii_lowercase(),
                        "PLAYER",
                        37,
                        1.25,
                    );
                }
                assert!(candidate.upgrade_template(NAME).is_none());
                // Existing bounded compatibility publication deliberately
                // points elsewhere; a loader may never use it for this queue.
                let error = gamelogic::system::engine_stores::with_world_services(
                    &foreign.services.world_services,
                    || builder.restore_from_snapshot(&decoded, &mut candidate),
                )
                .unwrap_err()
                .to_string();
                assert!(
                    error.contains("Queued upgrade 'Upgrade_Owner50MissingDefinition'"),
                    "{error}"
                );
                assert!(
                    candidate.host_objects().registered_is_empty(),
                    "reject before admitting the producer queue"
                );
                drop(candidate);
            }
            foreign.reset();
            drop(foreign);
            assert_eq!(live.roster.players[&0].effective_supplies(), wallet);
            assert!(live.roster.players[&0].has_queued_upgrade(NAME));
            let head = upgrade_restore_head(&live, producer);
            assert_eq!(head.template_name, NAME);
            assert_eq!(head.construction_frames, 7);
            assert_eq!(head.cost.supplies, 37);
            assert_eq!(head.cost.power, 0);
            assert_eq!(head.total_time, 1.25);
            live.update_production(1.0 / 30.0);
            assert_eq!(upgrade_restore_head(&live, producer).construction_frames, 8);
            // This exercises a detached SnapshotBuilder candidate. The full
            // map/host transaction and its rollback are separate containing gates.
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn queued_upgrade_restore_preserves_authored_zero_and_fractional_continuation() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_upgrade_restore_preserves_authored_zero_and_fractional_continuation",
        || {
            use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
            worker_production_definition();
            // C++ Upgrade.cpp:143 truncates Real seconds*30 into Int, and
            // ProductionUpdate.cpp:687–707 observes completion after one update
            // for an authored zero/sub-frame duration. General/power do not
            // alter the release upgrade calculation.
            let cases: [(&str, f32, u32, u32, u32); 3] = [
                ("Upgrade_Owner50ZeroTime", 0.0, 0, 0, 1),
                ("Upgrade_Owner50FractionalTime", 1.25, 37, 7, 37),
                ("Upgrade_Owner50SubFrameTime", 0.005, 17, 0, 1),
            ];
            for (name, seconds, paid_cost, elapsed, terminal) in cases {
                let (mut source, producer) = production_world("Owner48WorkerGeneral");
                register_upgrade_restore_rule(&mut source, name, "PLAYER", paid_cost, seconds);
                let starting_wallet = queue_upgrade_restore_rule(&mut source, producer, name);
                for _ in 0..elapsed {
                    source.update_production(1.0 / 30.0);
                }
                let builder = SnapshotBuilder::new();
                let snapshot = builder.create_world_snapshot(&source).unwrap();
                let bytes = generals_save::codec::encode(&snapshot).unwrap();
                let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
                let mut restored = production_restore_receiver(&source);
                register_upgrade_restore_rule(&mut restored, name, "PLAYER", paid_cost, seconds);
                let (mut foreign, foreign_producer) = production_world("Owner48ForeignGeneral");
                assert_eq!(foreign_producer, producer);
                register_upgrade_restore_rule(&mut foreign, name, "OBJECT", 901, 9.75);
                gamelogic::system::engine_stores::with_world_services(
                    &foreign.services.world_services,
                    || builder.restore_from_snapshot(&decoded, &mut restored),
                )
                .unwrap();
                let head = upgrade_restore_head(&restored, producer);
                assert!(head.is_upgrade());
                assert_eq!(head.template_name, name);
                assert_eq!(head.total_time.to_bits(), seconds.to_bits());
                assert_eq!(head.construction_frames, elapsed);
                assert_eq!(
                    head.cost.supplies, paid_cost,
                    "retain already charged saved cost"
                );
                assert_eq!(head.cost.power, 0);
                assert_eq!(head.quantity_total, 1);
                assert_eq!(head.quantity_produced, 0);
                assert_eq!(
                    restored.roster.players[&0].effective_supplies(),
                    starting_wallet - paid_cost
                );
                assert_eq!(
                    restored.upgrade_type(name),
                    game_engine::common::system::upgrade::UpgradeType::Player
                );
                assert!(!std::sync::Arc::ptr_eq(
                    &source.upgrade_template(name).unwrap(),
                    &restored.upgrade_template(name).unwrap()
                ));
                foreign.reset();
                drop(foreign);
                for world in [&mut source, &mut restored] {
                    // Keep the producer operational while demonstrating that
                    // the research threshold ignores its player's power rate.
                    world.roster.players.get_mut(&0).unwrap().power_produced = 0;
                    for frame in elapsed..terminal - 1 {
                        world.update_production(1.0 / 30.0);
                        assert_eq!(
                            upgrade_restore_head(world, producer).construction_frames,
                            frame + 1
                        );
                        assert!(world.roster.players[&0].has_queued_upgrade(name));
                        assert!(!world.roster.players[&0].has_unlocked_upgrade(name));
                    }
                    world.update_production(1.0 / 30.0);
                    assert!(
                        world
                            .host_object(producer)
                            .unwrap()
                            .work.building_data
                            .as_ref()
                            .unwrap()
                            .production_queue
                            .is_empty()
                    );
                    assert!(!world.roster.players[&0].has_queued_upgrade(name));
                    assert!(world.roster.players[&0].has_unlocked_upgrade(name));
                    assert_eq!(
                        world.roster.players[&0].effective_supplies(),
                        starting_wallet - paid_cost
                    );
                }
            }
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn queued_upgrade_restore_cancellation_ignores_same_name_object_power() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "queued_upgrade_restore_cancellation_ignores_same_name_object_power",
        || {
            use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
            const NAME: &str = "Upgrade_Owner50PowerCollision";
            worker_production_definition();
            let (mut source, producer) = production_world("Owner48WorkerGeneral");
            let mut collision = ThingTemplate::new(NAME);
            collision.construction.build_cost = Resources {
                supplies: 5_000,
                power: -201,
            };
            collision.construction.build_time = 99.0;
            source.definitions.templates.insert(NAME.into(), collision);
            register_upgrade_restore_rule(&mut source, NAME, "PLAYER", 37, 1.25);
            source.roster.players.get_mut(&0).unwrap().power_available = 41;
            let initial_wallet = queue_upgrade_restore_rule(&mut source, producer, NAME);
            for _ in 0..7 {
                source.update_production(1.0 / 30.0);
            }
            let builder = SnapshotBuilder::new();
            let saved = builder.create_world_snapshot(&source).unwrap();
            let bytes = generals_save::codec::encode(&saved).unwrap();
            let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
            let mut restored = production_restore_receiver(&source);
            register_upgrade_restore_rule(&mut restored, NAME, "PLAYER", 37, 1.25);
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            assert_eq!(upgrade_restore_head(&restored, producer).cost.supplies, 37);
            assert_eq!(upgrade_restore_head(&restored, producer).cost.power, 0);
            let before_power = restored.roster.players[&0].power_available;
            let (mut foreign, foreign_producer) = production_world("Owner48ForeignGeneral");
            assert_eq!(foreign_producer, producer);
            foreign.roster.players.get_mut(&0).unwrap().resources.supplies = 901;
            foreign.roster.players.get_mut(&0).unwrap().power_available = 82;
            register_upgrade_restore_rule(&mut foreign, NAME, "OBJECT", 911, 9.75);
            assert!(gamelogic::system::engine_stores::with_world_services(
                &foreign.services.world_services,
                || restored.cancel_production_at_index(producer, 0),
            ));
            assert_eq!(restored.roster.players[&0].effective_supplies(), initial_wallet);
            assert_eq!(
                restored.roster.players[&0].power_available, before_power,
                "C++ upgrade refund changes money only"
            );
            assert!(!restored.roster.players[&0].has_queued_upgrade(NAME));
            assert!(
                !restored.cancel_production_at_index(producer, 0),
                "paid cost refunded once"
            );
            assert_eq!(restored.roster.players[&0].effective_supplies(), initial_wallet);
            assert_eq!(foreign.roster.players[&0].effective_supplies(), 901);
            assert_eq!(foreign.roster.players[&0].power_available, 82);
            foreign.reset();
            drop(foreign);
            assert_eq!(
                upgrade_restore_head(&source, producer).construction_frames,
                7
            );
            assert!(source.roster.players[&0].has_queued_upgrade(NAME));
            assert_eq!(source.roster.players[&0].effective_supplies(), initial_wallet - 37);
            assert_eq!(source.roster.players[&0].power_available, 41);
        },
    );
}

#[test]
fn production_energy_rules_are_zero_until_authored_and_two_worlds_are_independent() {
    use game_engine::common::ini::ini_game_data::ProductionEnergyRules;
    let mut a = GameLogic::new();
    let mut b = GameLogic::new();
    ensure_test_player_for_team(&mut a, Team::USA);
    ensure_test_player_for_team(&mut b, Team::USA);
    assert_eq!(a.production_power_factor_for_player(0), 0.01);
    let authored = "GameData\nLowEnergyPenaltyModifier=1\nMinLowEnergyProductionSpeed=.5\nMaxLowEnergyProductionSpeed=.8\nMaxLineBuildObjects=50\nEnd";
    let rules = ProductionEnergyRules::default()
        .overlay_ini_text(authored)
        .unwrap();
    a.admit_production_energy_base(rules);
    let retained = *a.production_energy_rules();
    assert_eq!(a.line_build_object_limit(), 50);
    assert!(
        retained
            .overlay_ini_text("GameData\nMinLowEnergyProductionSpeed=invalid\nEnd")
            .is_err()
    );
    assert_eq!(*a.production_energy_rules(), retained);
    b.admit_production_energy_base(ProductionEnergyRules::default());
    for world in [&mut a, &mut b] {
        ensure_test_barracks_template(world);
        ensure_test_infantry_template(world);
        world.definitions.templates.get_mut("TestInfantry").unwrap().construction.build_time = 1.0;
        world.roster.players.get_mut(&0).unwrap().resources.supplies = 10_000;
    }
    let aid = a
        .create_object_for_player("TestBarracks", 0, glam::Vec3::ZERO)
        .unwrap();
    let bid = b
        .create_object_for_player("TestBarracks", 0, glam::Vec3::ZERO)
        .unwrap();
    assert_eq!(aid, bid, "same IDs cannot select another owner's rules");
    assert!(a.enqueue_production(aid, "TestInfantry".into()));
    assert!(b.enqueue_production(bid, "TestInfantry".into()));
    let mut previous = 0;
    for _ in 0..10 {
        b.update_production(1.0 / 30.0);
        a.update_production(1.0 / 30.0);
        assert_eq!(a.production_power_factor_for_player(0), 0.5);
        assert_eq!(b.production_power_factor_for_player(0), 0.01);
        let frames = a
            .host_object(aid)
            .unwrap()
            .work.building_data
            .as_ref()
            .unwrap()
            .production_queue[0]
            .construction_frames;
        assert!(
            frames > previous,
            "actual queue uses owner's selected frame rate"
        );
        previous = frames;
    }
    // CPP truncates the frame carrier to 30. Progress stores seconds, so
    // normalize by the preserved carrier instead of assuming exactly 1 second.
    let head_a = &a
        .host_object(aid)
        .unwrap()
        .work.building_data
        .as_ref()
        .unwrap()
        .production_queue[0];
    let head_b = &b
        .host_object(bid)
        .unwrap()
        .work.building_data
        .as_ref()
        .unwrap()
        .production_queue[0];
    for head in [head_a, head_b] {
        assert_eq!(
            generals_sim::production::production_total_logic_frames(head.total_time, false, 1.0),
            30
        );
        assert_eq!(head.construction_frames, 10);
    }
    assert!(
        (head_a.progress / head_a.total_time - 10.0 / 60.0).abs() < 1e-5,
        "CPP 30/.5=60 frames"
    );
    assert!(
        (head_b.progress / head_b.total_time - 10.0 / 3000.0).abs() < 1e-5,
        "CPP zero rules guard gives30/.01=3000 frames"
    );
    b.reset();
    drop(b);
    a.update_production(1.0 / 30.0);
    let head = &a
        .host_object(aid)
        .unwrap()
        .work.building_data
        .as_ref()
        .unwrap()
        .production_queue[0];
    assert_eq!(head.construction_frames, 11);
    assert!((head.progress / head.total_time - 11.0 / 60.0).abs() < 1e-5);
    assert_eq!(*a.production_energy_rules(), retained);
    a.definitions.map_definitions.production_energy.effective = retained.overlay_ini_text("GameData\nMinLowEnergyProductionSpeed=.7\nEnd\nGameData\nMaxLowEnergyProductionSpeed=.75\nMaxLineBuildObjects=7\nEnd").unwrap();
    assert_eq!(a.production_energy_rules().min_speed, 0.7);
    assert_eq!(a.production_energy_rules().max_speed, 0.75);
    assert_eq!(a.line_build_object_limit(), 7);
    a.reset();
    assert_eq!(a.line_build_object_limit(), 50);
    assert_eq!(
        *a.production_energy_rules(),
        retained,
        "reset drops map overrides to admitted engine baseline"
    );
}

#[test]
fn production_energy_game_data_uses_cpp_compact_delimiters_and_atomic_inheritance() {
    use game_engine::common::ini::ini_game_data::ProductionEnergyRules;
    let zero = ProductionEnergyRules::default();
    assert_eq!(zero.penalty, 0.0);
    let compact = zero.overlay_ini_text("GameData\nLowEnergyPenaltyModifier=1\nMinLowEnergyProductionSpeed=.5\nMaxLowEnergyProductionSpeed=.8\nEnd").unwrap();
    let mixed = zero.overlay_ini_text("GameData\n LowEnergyPenaltyModifier = 1 ; comment\n MinLowEnergyProductionSpeed .5\n MaxLowEnergyProductionSpeed= .8\nEnd").unwrap();
    assert_eq!(
        compact, mixed,
        "CPP INI::m_seps treats '=' as a delimiter independent of spacing"
    );
    let inherited = compact.overlay_ini_text("GameData\nMinLowEnergyProductionSpeed=.7\nEnd\nGameData\nMaxLowEnergyProductionSpeed =.75\nEnd").unwrap();
    assert_eq!(inherited.penalty, 1.0);
    assert_eq!(inherited.min_speed, 0.7);
    assert_eq!(inherited.max_speed, 0.75);
    let mut owner = GameLogic::new();
    owner.admit_production_energy_base(compact);
    let malformed = owner.production_energy_rules().overlay_ini_text(
        "GameData\nMinLowEnergyProductionSpeed=.6\nMaxLowEnergyProductionSpeed=invalid\nEnd",
    );
    assert!(malformed.is_err());
    assert_eq!(
        *owner.production_energy_rules(),
        compact,
        "partially parsed malformed draft never changes the owner"
    );
    assert!(
        compact
            .overlay_ini_text("GameData\nMinLowEnergyProductionSpeed=.6")
            .is_err(),
        "missing End remains an error"
    );
}
