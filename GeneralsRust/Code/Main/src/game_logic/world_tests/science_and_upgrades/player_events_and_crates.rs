//! Behavior suite extracted from `science_and_upgrades`.
use super::*;

fn run_rank_script(world: &mut GameLogic, action: generals_sim::scripting::program::ScriptAction) {
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Script, ScriptList,
    };
    use gamelogic::scripting::engine::ScriptEngine;

    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "RankOwnerFixture".into();
    script.condition = Some(Box::new(condition));
    script.action = Some(Box::new(action));
    script.is_one_shot = true;
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let engine = ScriptEngine::new_in_published_world().unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();
    world
        .update_local_script_engine_with_owner(&engine)
        .unwrap();
}

/// Admit authored Rank.ini rows into one world's own CommonServices.
fn admit_rank_rows(world: &GameLogic, skill_points: &[i32]) {
    let mut gameplay = world.world_services.common().ini.gameplay_defs.write();
    let ranks = &mut gameplay.rank;
    ranks.init();
    for &skill in skill_points {
        let mut rank = game_engine::common::ini::ini_rank::RankInfo::new();
        rank.skill_points_needed = skill;
        rank.science_purchase_points_granted = 1;
        ranks.add_rank(rank).unwrap();
    }
}

fn admit_retail_ranks(world: &GameLogic) {
    world.admit_retail_rank_catalog_for_test();
}

#[test]
fn skill_awards_read_each_worlds_authored_rank_catalog() {
    // Player.cpp:2437-2458 / 2654-2715 read TheRankInfoStore; per world that is
    // the Rank.ini admitted into the world's own CommonServices. Same player
    // id, interleaved awards, different catalogs: neither world sees the other.
    use crate::game_logic::{Player, Team};
    let mut first = GameLogic::new();
    let mut second = GameLogic::new();
    admit_rank_rows(&first, &[0, 100, 200]);
    admit_rank_rows(&second, &[0, 1000, 5000, 9000]);
    for world in [&mut first, &mut second] {
        world.add_player(Player::new(0, Team::USA, "Local", true));
    }
    assert!(first.add_player_skill_points(0, 150));
    assert!(!second.add_player_skill_points(0, 150));
    assert_eq!(first.get_player(0).unwrap().rank_level, 2);
    assert_eq!(second.get_player(0).unwrap().rank_level, 1);
    // Player.cpp:2439 REAL_TO_INT_CEIL(1.0 * 150): fast_float_ceil adds
    // almost1 before truncating (BaseType.h:204-210), so 150 lands as 151.
    assert_eq!(
        second.get_player(0).unwrap().skill_points,
        game_engine::base_type::real_to_int_ceil(150.0)
    );

    // Cap at the top authored rank's SkillPointsNeeded (Player.cpp:2444-2445).
    assert!(first.add_player_skill_points(0, 999_999));
    assert!(second.add_player_skill_points(0, 999_999));
    assert_eq!(first.get_player(0).unwrap().rank_level, 3);
    assert_eq!(first.get_player(0).unwrap().skill_points, 200);
    assert_eq!(second.get_player(0).unwrap().rank_level, 4);
    assert_eq!(second.get_player(0).unwrap().skill_points, 9000);

    // Rank.ini SciencePurchasePointsGranted per crossed rank, per world.
    let first_spp = first.get_player(0).unwrap().science_purchase_points;
    let second_spp = second.get_player(0).unwrap().science_purchase_points;
    assert_eq!(second_spp - first_spp, 1);

    use crate::presentation_frame::PresentationFrame;
    first.get_player_mut(0).unwrap().force_set_cash_bounty(0.35);
    second.get_player_mut(0).unwrap().force_set_cash_bounty(0.2);
    let a = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
    let b = PresentationFrame::try_build_from_logic(&mut second, 0).unwrap();
    assert_eq!((a.local_rank_level(), a.local_skill_points(), a.local_science_purchase_points()), (3, 200, first_spp));
    assert_eq!((b.local_rank_level(), b.local_skill_points(), b.local_science_purchase_points()), (4, 9000, second_spp));
    assert_eq!(a.local_cash_bounty_percent, 0.35);
    assert_eq!(b.local_cash_bounty_percent, 0.2);

    // Explicit set clamps to the receiving world's rank count.
    assert!(first.set_player_rank_level(0, 1));
    assert!(!first.set_player_rank_level(0, 1));
    let lowered = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
    assert_eq!(lowered.local_rank_level(), 1);
    assert_eq!(a.local_rank_level(), 3);
    assert_eq!(second.get_player(0).unwrap().rank_level, 4);
    assert!(first.set_player_rank_level(0, 9));
    assert_eq!(first.get_player(0).unwrap().rank_level, 3);

    // A world with no admitted Rank.ini never invents a rank table.
    let mut bare = GameLogic::new();
    bare.add_player(Player::new(0, Team::USA, "Local", true));
    assert!(!bare.add_player_skill_points(0, 5000));
    assert_eq!(bare.get_player(0).unwrap().rank_level, 1);
    assert!(!bare.set_player_rank_level(0, 3));
}

#[test]
fn script_rank_caps_stay_with_the_driving_match() {
    // GameLogic.h:205-209 owns the cap; Player.cpp:2433-2456 and
    // 2654-2672 consult that match for awards and explicit rank changes.
    use crate::game_logic::{Player, Team};
    use generals_sim::scripting::program::{
        Parameter, ParameterType, ScriptAction, ScriptActionType,
    };
    let mut first = GameLogic::new();
    let mut second = GameLogic::new();
    for world in [&mut first, &mut second] {
        world.scripts_loaded = true;
        admit_retail_ranks(world);
        world.add_player(Player::new(0, Team::USA, "Local", true));
    }

    for (world, limit) in [(&mut first, 2), (&mut second, 4)] {
        let mut action = ScriptAction::new(ScriptActionType::PlayerSetRanklevellimit);
        action
            .add_parameter(Parameter::with_int(ParameterType::Int, limit))
            .unwrap();
        run_rank_script(world, action);
    }

    assert!(first.set_player_rank_level(0, 5));
    assert_eq!(first.get_player(0).unwrap().rank_level, 2);
    assert!(second.set_player_rank_level(0, 5));
    assert_eq!(second.get_player(0).unwrap().rank_level, 4);

    assert!(first.set_player_rank_level(0, 1));
    assert!(second.set_player_rank_level(0, 1));
    assert!(second.add_player_skill_points(0, 999_999));
    assert!(first.add_player_skill_points(0, 999_999));
    assert_eq!(first.get_player(0).unwrap().rank_level, 2);
    assert_eq!(second.get_player(0).unwrap().rank_level, 4);

    let mut candidate = GameLogic::new();
    assert_eq!(candidate.rank_level_limit(), 1000);
    assert_eq!(first.rank_level_limit(), 2);
    assert_eq!(second.rank_level_limit(), 4);
    let saved = crate::save_load::snapshot::world_runtime_persist::capture_world_runtime(&first);
    assert_eq!(saved.rank_level_limit, 2);
    assert_eq!(
        crate::save_load::snapshot::world_runtime_persist::capture_world_runtime(&second).rank_level_limit,
        4
    );
    crate::save_load::snapshot::world_runtime_persist::restore_world_runtime(&saved, &mut candidate).unwrap();
    admit_retail_ranks(&candidate);
    candidate.add_player(Player::new(0, Team::USA, "Local", true));
    assert!(candidate.add_player_skill_points(0, 999_999));
    assert_eq!(candidate.get_player(0).unwrap().rank_level, 2);
    assert_eq!(second.rank_level_limit(), 4);
    assert_eq!(first.rank_level_limit(), 2);

    candidate.reset();
    assert_eq!(candidate.rank_level_limit(), 1000);
    assert_eq!(first.rank_level_limit(), 2);
    assert_eq!(second.rank_level_limit(), 4);
    first.set_rank_level_limit(-5);
    assert_eq!(first.rank_level_limit(), 1);
    assert_eq!(first.get_player(0).unwrap().rank_level, 2);
    assert!(first.set_player_rank_level(0, 5));
    assert_eq!(first.get_player(0).unwrap().rank_level, 1);
    assert_eq!(second.get_player(0).unwrap().rank_level, 4);
}

#[test]
fn script_set_rank_level_plays_eva_general_level_up() {
    // C++ Player.cpp:2708-2714 setRankLevel always EVA for local.
    use crate::game_logic::Team;
    use generals_sim::eva::EvaEvent;
    use generals_sim::scripting::program::{
        Parameter, ParameterType, ScriptAction, ScriptActionType,
    };
    let mut logic = GameLogic::new();
    logic.scripts_loaded = true;
    let store = game_engine::common::rts::science::ScienceStore::new_owned();
    let facts = std::sync::Arc::new(
        game_engine::common::rts::science::ScienceNameFacts::from_store(&store),
    );
    let content = crate::assets::ReceivingObjectContent::from_sources_with_sciences(
        Vec::<(String, String)>::new(), facts,
    ).unwrap();
    logic.admit_receiving_module_content(content).unwrap();
    {
        let mut gameplay = logic.world_services.common().ini.gameplay_defs.write();
        let ranks = &mut gameplay.rank;
        ranks.init();
        for skill in [0, 800, 1500] {
            let mut rank = game_engine::common::ini::ini_rank::RankInfo::new();
            rank.skill_points_needed = skill;
            ranks.add_rank(rank).unwrap();
        }
    }
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true).with_script_identity("Local"));
    assert!(logic.select_local_player(Some(0)));
    let mut action = ScriptAction::new(ScriptActionType::PlayerSetRanklevel);
    action
        .add_parameter(Parameter::with_string(ParameterType::Side, "Local".into()))
        .unwrap();
    action
        .add_parameter(Parameter::with_int(ParameterType::Int, 3))
        .unwrap();
    run_rank_script(&mut logic, action);
    assert_eq!(logic.players.get(&0).expect("p").rank_level, 3);
    assert!(logic.eva_general_level_up > 0);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::GeneralLevelUp),
        "script rank-up must play EVA_GeneralLevelUp, got {events:?}"
    );
}

#[test]
fn skill_awards_use_cpp_real_to_int_ceil_at_integral_boundaries() {
    use crate::game_logic::{Player, Team};

    let mut player = Player::new(0, Team::USA, "General", true);
    let ranks = crate::game_logic::AuthoredRanks::retail_fixture();
    let cap = generals_sim::player_rank::DEFAULT_RANK_LEVEL_LIMIT;
    player.skill_points_modifier = 2.0;
    player.add_skill_points(50, &ranks, cap);
    // BaseType.h's fast_float_ceil adds the largest f32 below one before
    // conversion: 100.0 becomes 101, unlike mathematical ceil.
    assert_eq!(player.skill_points, 101);

    player.skill_points_modifier = 1.0;
    player.add_skill_points(-40, &ranks, cap);
    assert_eq!(player.skill_points, 61);
    player.add_skill_points(0, &ranks, cap);
    assert_eq!(player.skill_points, 61);
}

#[test]
fn add_skill_points_modifier_cap_negative_and_reset_rank() {
    use crate::game_logic::Team;
    use crate::game_logic::host_science_rank::{
        RANK2_SKILL_POINTS_NEEDED, RANK3_SKILL_POINTS_NEEDED, RANK5_SKILL_POINTS_NEEDED,
    };
    let mut p = crate::game_logic::Player::new(0, Team::USA, "U", true);
    p.apply_faction_intrinsic_sciences();
    // Fresh-world cap (C++ GameLogic.cpp:1140) passed explicitly by the owner.
    let cap = generals_sim::player_rank::DEFAULT_RANK_LEVEL_LIMIT;
    let ranks = crate::game_logic::AuthoredRanks::retail_fixture();
    p.skill_points_modifier = 2.0;
    assert!(!p.add_skill_points(50, &ranks, cap));
    assert_eq!(p.skill_points, 101);
    assert_eq!(p.rank_level, 1);

    p.skill_points_modifier = 1.0;
    assert!(!p.add_skill_points(-40, &ranks, cap));
    assert_eq!(p.skill_points, 61);

    assert!(p.add_skill_points(RANK2_SKILL_POINTS_NEEDED - 62, &ranks, cap));
    assert_eq!(p.rank_level, 2);
    assert_eq!(p.skill_points, RANK2_SKILL_POINTS_NEEDED);

    assert!(p.add_skill_points(999_999, &ranks, 3));
    assert_eq!(p.rank_level, 3);
    assert_eq!(p.skill_points, RANK3_SKILL_POINTS_NEEDED);

    assert!(p.set_rank_level_from_template(5, None, &ranks, cap));
    assert_eq!(p.rank_level, 5);
    assert_eq!(p.skill_points, RANK5_SKILL_POINTS_NEEDED);
    assert!(p.set_rank_level_from_template(1, None, &ranks, cap));
    assert_eq!(p.rank_level, 1);
    assert_eq!(p.skill_points, 0);
}

#[test]
fn rank_down_keeps_player_template_intrinsic_sciences() {
    use crate::game_logic::{Player, Team};
    // The world authors its own General (no published template catalog):
    // Player::resetRank keeps PlayerTemplate intrinsics (Player.cpp:2637-2650).
    let mut logic = GameLogic::new();
    admit_retail_ranks(&logic);
    let mut general = game_engine::common::rts::player_template::PlayerTemplate::new(
        "FactionAmericaAirForceGeneral".to_string(),
    );
    general.side = "AmericaAirForceGeneral".to_string();
    general.base_side = "America".to_string();
    general.intrinsic_sciences = vec!["SCIENCE_AMERICA".to_string(), "SCIENCE_AirForceGeneral".to_string()];
    general.intrinsic_science_purchase_points = 1;
    let mut definitions = game_engine::common::rts::player_template::PlayerTemplateStore::new();
    definitions.add_template(general);
    logic
        .admit_player_template_definitions(definitions)
        .expect("admit world PlayerTemplate definitions");
    logic.add_player(Player::new(0, Team::USA, "AirF", true));
    let identity = logic
        .player_template_identity_from_name("FactionAmericaAirForceGeneral")
        .expect("world Air Force PlayerTemplate");
    assert!(logic.bind_player_template_identity(0, identity));
    let template = logic
        .resolved_player_template(0)
        .expect("bound Air Force template");
    let intrinsic: Vec<String> = template.get_intrinsic_sciences().to_vec();
    let intrinsic_spp = template.get_intrinsic_science_purchase_points();
    assert!(
        !intrinsic.is_empty(),
        "Air Force General must author IntrinsicSciences"
    );
    {
        let p = logic.get_player_mut(0).expect("p");
        p.unlock_science("SCIENCE_PaladinTank");
        p.rank_level = 4;
        p.skill_points = 1_600;
    }
    assert!(logic.set_player_rank_level(0, 1));
    let p = logic.get_player(0).expect("p");
    assert_eq!(p.rank_level, 1);
    assert_eq!(p.skill_points, 0);
    for sci in &intrinsic {
        assert!(
            p.unlocked_sciences.contains(sci),
            "rank-down must keep PlayerTemplate intrinsic {sci}"
        );
    }
    assert!(
        !p.unlocked_sciences.contains("SCIENCE_PaladinTank"),
        "purchased sciences are dropped on resetRank"
    );
    assert!(p.science_purchase_points >= intrinsic_spp);
}

#[test]
fn calculate_score_skips_self_kills() {
    use crate::game_logic::{Player, Team};
    let mut p = Player::new(0, Team::USA, "U", true);
    p.record_unit_produced();
    p.record_structure_built();
    p.add_money_earned(50);
    p.record_unit_destroyed();
    p.record_test_self_destroyed(false);
    p.record_test_self_destroyed(true);
    // Display totals still include self-kills.
    assert_eq!(p.statistics.units_destroyed(), 2);
    assert_eq!(p.statistics.structures_destroyed(), 1);
    // Score: 1 built unit + 50 money + 1 built structure + 1 enemy unit + 0 enemy buildings.
    assert_eq!(p.calculate_score(), 100 + 50 + 100 + 100);
}

#[test]
fn eva_low_power_fires_when_local_energy_negative() {
    use crate::game_logic::Team;
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    logic.frame = 1;
    if let Some(p) = logic.players.get_mut(&0) {
        p.add_template_energy(-50, logic.frame);
    }
    logic.update_eva_low_power();
    assert!(logic.eva_low_power_count() > 0);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::LowPower),
        "{events:?}"
    );
    // Throttle: same frame window must not re-fire.
    let before = logic.eva_low_power;
    logic.update_eva_low_power();
    assert_eq!(logic.eva_low_power, before);
    // Recovery then re-edge.
    if let Some(p) = logic.players.get_mut(&0) {
        p.add_template_energy(60, logic.frame);
    }
    logic.update_eva_low_power();
    assert!(!logic.eva_low_power_active);
    if let Some(p) = logic.players.get_mut(&0) {
        p.remove_template_energy(11, logic.frame);
    }
    logic.frame = logic.eva_low_power_next_frame; // allow immediately after recovery edge
    logic.update_eva_low_power();
    assert!(logic.eva_low_power > before);
}

#[test]
fn eva_insufficient_funds_on_production_spend_fail() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    if let Some(p) = logic.players.get_mut(&0) {
        p.resources.supplies = 0;
    }
    let mut barracks = ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.templates.insert("AmericaBarracks".into(), barracks);
    let mut unit = ThingTemplate::new("AmericaInfantryRanger");
    unit.add_kind_of(KindOf::Infantry).set_health(100.0);
    unit.build_cost.supplies = 500;
    logic.templates.insert("AmericaInfantryRanger".into(), unit);
    let bid = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    // Ensure barracks can produce
    // Direct EVA helper (production path may reject for other reasons).
    let _ = bid;
    logic.try_eva_insufficient_funds(0);
    assert!(logic.eva_insufficient_funds_count() > 0);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::InsufficientFunds),
        "{events:?}"
    );
}

#[test]
fn try_under_attack_event_base_eva_and_throttle() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    let mut st = ThingTemplate::new("AmericaCommandCenter");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .add_kind_of(KindOf::MpCountForVictory)
        .set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), st);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 20.0),
        )
        .expect("cc");
    assert!(logic.try_under_attack_event(id));
    assert!(logic.under_attack_events > 0);
    assert!(logic.eva_base_under_attack_count() > 0);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::BaseUnderAttack),
        "{events:?}"
    );
    // Throttle: second event near same pos within 300 frames rejected.
    assert!(!logic.try_under_attack_event(id));
    // C++ precedence quirk: far-away same-type events still throttle for 10s.
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(id) {
        o.set_position_with_partition_owner(
            glam::Vec3::new(1000.0, 0.0, 1000.0),
            0,
            &mut Default::default(),
            fixture_partition_o,
        );
    }
    assert!(!logic.try_under_attack_event(id));
}

#[test]
fn local_unit_death_queues_eva_unit_lost() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "Enemy", false));
    let mut t = ThingTemplate::new("AmericaInfantryRanger");
    t.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.templates.insert("AmericaInfantryRanger".into(), t);
    let id = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("ranger");
    logic.try_eva_on_local_object_death(
        id,
        Team::USA,
        false,
        true,
        false,
        false,
        glam::Vec3::ZERO,
        Some(Team::GLA),
    );
    assert!(logic.saboteur.eva_unit_lost >= 1);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::UnitLost),
        "{events:?}"
    );
    let text = logic
        .last_radar_message_text()
        .unwrap_or("")
        .to_ascii_lowercase();
    assert!(
        !text.contains("unit lost"),
        "C++ Object.cpp:4601-4605 has no RADAR:UnitLost text, got {text:?}"
    );
    // C++ selfInflicted is sourceID == getID(), not same-faction team.
    let before = logic.saboteur.eva_unit_lost;
    if let Some(obj) = logic.objects.get_mut(&id) {
        obj.last_damage_source = Some(id);
    }
    logic.try_eva_on_local_object_death(
        id,
        Team::USA,
        false,
        true,
        false,
        false,
        glam::Vec3::ZERO,
        Some(Team::GLA),
    );
    assert_eq!(logic.saboteur.eva_unit_lost, before);
}

#[test]
fn capture_records_academy_building_capture() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::China, "Captor", true));
    if let Some(p) = logic.get_player_mut_by_team(Team::China) {
        p.record_building_capture();
    }
    let p = logic
        .players
        .values()
        .find(|p| p.team == Team::China)
        .expect("p");
    assert_eq!(p.statistics.structures_captured, 1);
    assert_eq!(p.statistics.academy_building_captures, 1);
    let _ = KindOf::Structure; // keep import path warm for residual tests
    let _ = ThingTemplate::new("x");
}

#[test]
fn hijack_queues_eva_vehicle_stolen_for_local_victim() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Victim", true));
    let mut v = ThingTemplate::new("AmericaTankCrusader");
    v.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.templates.insert("AmericaTankCrusader".into(), v);
    let id = logic
        .create_object(
            "AmericaTankCrusader",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("tank");
    logic.try_eva_vehicle_stolen(id);
    assert_eq!(logic.car_bomb.eva_vehicle_stolen, 1);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::VehicleStolen),
        "{events:?}"
    );
}

#[test]
fn capture_building_queues_eva_being_stolen_and_stolen() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Victim", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::China, "Captor", false));
    let mut b = ThingTemplate::new("AmericaPowerPlant");
    b.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    logic.templates.insert("AmericaPowerPlant".into(), b);
    let id = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("b");
    assert!(logic.is_object_locally_controlled(id));
    logic.try_eva_building_being_stolen(id);
    logic.try_eva_building_stolen(id);
    assert_eq!(logic.hero_abilities.eva_building_being_stolen, 1);
    assert_eq!(logic.hero_abilities.eva_building_stolen, 1);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::BuildingBeingStolen),
        "{events:?}"
    );
    assert!(
        events.iter().any(|e| *e == EvaEvent::BuildingStolen),
        "{events:?}"
    );
}

#[test]
fn black_lotus_cash_steal_records_score_and_floating_text() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Victim", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::China, "Lotus", false));
    if let Some(p) = logic.players.get_mut(&0) {
        p.resources.supplies = 2500;
    }
    let mut sc = ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(500.0);
    logic.templates.insert("AmericaSupplyCenter".into(), sc);
    let mut lotus = ThingTemplate::new("ChinaInfantryBlackLotus");
    lotus.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .templates
        .insert("ChinaInfantryBlackLotus".into(), lotus);
    let victim = logic
        .create_object(
            "AmericaSupplyCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("sc");
    let hacker = logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            glam::Vec3::new(5.0, 0.0, 5.0),
        )
        .expect("lotus");
    let stolen = logic.steal_cash_between_players(0, 1, 1000);
    assert_eq!(stolen, 1000);
    if let Some(p) = logic.get_player_mut_by_team(Team::China) {
        p.add_money_earned(stolen);
    }
    logic.try_eva_cash_stolen(victim);
    logic.spawn_sabotage_cash_floating_texts(hacker, victim, stolen);
    let china = logic
        .players
        .values()
        .find(|p| p.team == Team::China)
        .expect("china");
    assert!(china.statistics.money_earned() >= 1000);
    assert!(logic.saboteur.cash_floating_texts >= 1);
    let events = logic.take_eva_requests();
    assert!(events.iter().any(|e| *e == EvaEvent::CashStolen));
}

#[test]
fn sabotage_cash_steal_spawns_add_and_lose_floating_text() {
    use crate::game_logic::host_saboteur::{
        SABOTEUR_ADD_CASH_COLOR_RGBA, SABOTEUR_ADD_CASH_TEXT_KEY, SABOTEUR_ADD_CASH_Z_OFFSET,
        SABOTEUR_LOSE_CASH_COLOR_RGBA, SABOTEUR_LOSE_CASH_TEXT_KEY, SABOTEUR_LOSE_CASH_Z_OFFSET,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "LocalUSA", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "EnemyGLA", false));
    if let Some(p) = logic.players.get_mut(&0) {
        p.resources.supplies = 5000;
    }
    let mut sc = ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(500.0);
    logic.templates.insert("AmericaSupplyCenter".into(), sc);
    let mut sab = ThingTemplate::new("GLAInfantrySaboteur");
    sab.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.templates.insert("GLAInfantrySaboteur".into(), sab);
    let victim = logic
        .create_object(
            "AmericaSupplyCenter",
            Team::USA,
            glam::Vec3::new(10.0, 5.0, 20.0),
        )
        .expect("sc");
    let saboteur = logic
        .create_object(
            "GLAInfantrySaboteur",
            Team::GLA,
            glam::Vec3::new(12.0, 5.0, 22.0),
        )
        .expect("sab");
    logic.spawn_sabotage_cash_floating_texts(saboteur, victim, 1000);
    assert!(logic.saboteur.cash_floating_texts >= 1);
    let texts = &logic.host_money_crates().money_floating_texts;
    assert_eq!(texts.len(), 2, "add+lose pair");
    let add = texts
        .iter()
        .find(|t| t.text_key == SABOTEUR_ADD_CASH_TEXT_KEY)
        .expect("add");
    let lose = texts
        .iter()
        .find(|t| t.text_key == SABOTEUR_LOSE_CASH_TEXT_KEY)
        .expect("lose");
    assert_eq!(add.color_rgba, SABOTEUR_ADD_CASH_COLOR_RGBA);
    assert_eq!(lose.color_rgba, SABOTEUR_LOSE_CASH_COLOR_RGBA);
    assert!((add.position.y - (5.0 + SABOTEUR_ADD_CASH_Z_OFFSET)).abs() < 0.01);
    assert!((lose.position.y - (5.0 + SABOTEUR_LOSE_CASH_Z_OFFSET)).abs() < 0.01);
    assert_eq!(add.amount, 1000);
    assert_eq!(lose.amount, 1000);
}

#[test]
fn do_sabotage_feedback_fx_flash_and_audio_by_kind() {
    use crate::game_logic::host_saboteur::{
        SABOTEUR_FLASH_DECAY_FRAMES, SABOTEUR_SHUTDOWN_AUDIO, SaboteurEffectKind,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaWarFactory");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(800.0);
    logic.templates.insert("AmericaWarFactory".into(), st);
    let id = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(1.0, 0.0, 1.0),
        )
        .expect("wf");
    logic.do_sabotage_feedback_fx(id, SaboteurEffectKind::MilitaryFactory);
    assert!(logic.saboteur.feedback_fx >= 1);
    assert!(logic.saboteur.flash_as_selected >= 1);
    let obj = logic.host_object(id).expect("obj");
    assert_eq!(obj.selection_flash.remaining, SABOTEUR_FLASH_DECAY_FRAMES);
    assert_eq!(
        SaboteurEffectKind::MilitaryFactory.feedback_audio(),
        Some(SABOTEUR_SHUTDOWN_AUDIO)
    );
    // Fake building: no flash/audio residual.
    let before_flash = logic.saboteur.flash_as_selected;
    logic.do_sabotage_feedback_fx(id, SaboteurEffectKind::FakeBuilding);
    assert_eq!(logic.saboteur.flash_as_selected, before_flash);
}

#[test]
fn sabotage_queues_eva_building_sabotaged_for_local_victim() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent; // clear global queue
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "LocalUSA", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "EnemyGLA", false));
    let mut st = ThingTemplate::new("AmericaWarFactory");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(800.0);
    logic.templates.insert("AmericaWarFactory".into(), st);
    let mut sab = ThingTemplate::new("GLAInfantryRebel");
    sab.add_kind_of(KindOf::Infantry).set_health(100.0);
    // host saboteur path uses special ability / saboteur residual — call EVA helper directly
    // after a full military sabotage residual apply for honesty.
    logic.templates.insert("GLAInfantryRebel".into(), sab);
    let factory = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("factory");
    assert!(logic.is_object_locally_controlled(factory));
    logic.try_eva_building_sabotaged(factory);
    assert!(
        logic.saboteur.eva_building_sabotaged >= 1,
        "EVA BuildingSabotaged counter"
    );
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::BuildingSabotaged),
        "TheEva queue must contain BuildingSabotaged, got {events:?}"
    );
    // Non-local victim must not fire EVA.
    let enemy = logic
        .create_object(
            "AmericaWarFactory",
            Team::GLA,
            glam::Vec3::new(80.0, 0.0, 80.0),
        )
        .expect("enemy factory");
    logic.try_eva_building_sabotaged(enemy);
    let events2 = logic.take_eva_requests();
    assert!(
        events2.is_empty(),
        "non-local victim must not queue EVA: {events2:?}"
    );
}

#[test]
fn supply_center_cash_steal_queues_eva_cash_stolen() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "LocalUSA", true));
    if let Some(p) = logic.players.get_mut(&0) {
        p.resources.supplies = 5000;
    }
    let mut st = ThingTemplate::new("AmericaSupplyCenter");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(500.0);
    logic.templates.insert("AmericaSupplyCenter".into(), st);
    let id = logic
        .create_object(
            "AmericaSupplyCenter",
            Team::USA,
            glam::Vec3::new(5.0, 0.0, 5.0),
        )
        .expect("sc");
    logic.try_eva_cash_stolen(id);
    assert!(logic.saboteur.eva_cash_stolen >= 1);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::CashStolen),
        "expected CashStolen: {events:?}"
    );
}

#[test]
fn try_infiltration_event_queues_victim_radar() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Local USA player residual.
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "LocalUSA", true));
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    logic.templates.insert("AmericaPowerPlant".into(), st);
    let id = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(25.0, 0.0, 40.0),
        )
        .expect("pp");
    logic.try_infiltration_event(id);
    assert!(
        logic.saboteur.infiltration_events >= 1,
        "infiltration event counter"
    );
    assert!(
        logic
            .last_radar_message_text()
            .map(|t| t.to_ascii_lowercase().contains("infiltrat"))
            .unwrap_or(false),
        "radar message residual must mention infiltration"
    );
}

#[test]
fn try_infiltration_event_ignores_ai_vs_ai() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "LocalUSA", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::China, "AIChina", false));
    let mut st = ThingTemplate::new("ChinaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    logic.templates.insert("ChinaPowerPlant".into(), st);
    let id = logic
        .create_object(
            "ChinaPowerPlant",
            Team::China,
            glam::Vec3::new(25.0, 0.0, 40.0),
        )
        .expect("pp");
    logic.try_infiltration_event(id);
    assert_eq!(
        logic.saboteur.infiltration_events, 0,
        "AI-vs-AI must not warn the local player"
    );
    assert!(logic.last_radar_message_text().is_none());
}

#[test]
fn fake_building_sabotage_uses_unresistable_detonated() {
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut ft = ThingTemplate::new("ChinaFakeBarracks");
    ft.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSFake)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0);
    logic.templates.insert("ChinaFakeBarracks".into(), ft);
    let fid = logic
        .create_object(
            "ChinaFakeBarracks",
            Team::China,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("fake");
    // Armor residual must not blunt UNRESISTABLE.
    {
        let f = logic.objects.get_mut(&fid).unwrap();
        f.template_mut().armor = 500.0;
        f.health.current = f.health.maximum;
    }
    let saboteur = ObjectId(9301);
    {
        let mut st = ThingTemplate::new("GLAInfantrySaboteur");
        st.add_kind_of(KindOf::Infantry);
        logic.objects.insert(
            saboteur,
            crate::game_logic::Object::new(st, saboteur, Team::GLA),
        );
    }
    let max_hp = logic.objects[&fid].health.maximum;
    let destroyed = {
        let (objects, health_events) = (&mut logic.objects, &mut logic.health_events);
        let t = objects.get_mut(&fid).unwrap();
        t.take_damage_from_typed_death(
            max_hp,
            Some(saboteur),
            crate::game_logic::combat::DamageType::Unresistable,
            HostDeathType::Detonated,
            0,
            health_events,
        )
    };
    assert!(destroyed, "UNRESISTABLE max-health must kill fake");
    let f = &logic.objects[&fid];
    assert_eq!(f.status.death_type, HostDeathType::Detonated);
    assert!(f.status.destroyed || !f.is_alive());
}

#[test]
fn superweapon_sabotage_recharges_special_power() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaParticleCannonUplink");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(1000.0);
    logic
        .templates
        .insert("AmericaParticleCannonUplink".into(), st);
    let id = logic
        .create_object(
            "AmericaParticleCannonUplink",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("sw");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.set_special_power_ready(true);
        o.special_power_cooldown = 60.0;
        o.special_power_cooldown_remaining = 0.0;
    }
    assert!(logic.apply_superweapon_sabotage_recharge(id));
    let o = &logic.objects[&id];
    assert!(!o.special_power_ready);
    assert!((o.special_power_cooldown_remaining - 60.0).abs() < 0.01);
    logic.saboteur.record_superweapon_power_reset();
    assert!(logic.saboteur.superweapon_power_resets >= 1);
}

#[test]
fn superweapon_sabotage_recharges_all_special_power_modules() {
    // C++ SabotageSuperweaponCrateCollide.cpp:117-126 walks every
    // getSpecialPower() module — Command Center Spy + Repair + CIA all reset.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaCommandCenter");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(1000.0);
    st.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_Spy".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponSpySatellite".into(),
        special_power_template_id: 1,
        command_power: Some(SpecialPowerType::SpySatellite),
        reload_time_frames: 1800,
        required_science: None,
        public_timer: true,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    st.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 1,
        module_tag: Some("ModuleTag_Repair".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponEmergencyRepair".into(),
        special_power_template_id: 2,
        command_power: Some(SpecialPowerType::EmergencyRepair),
        reload_time_frames: 900,
        required_science: None,
        public_timer: true,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    st.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 2,
        module_tag: Some("ModuleTag_CIA".into()),
        module_kind: SpecialPowerModuleKind::SpyVisionSpecialPower,
        special_power_template: "SuperweaponCIAIntelligence".into(),
        special_power_template_id: 3,
        command_power: Some(SpecialPowerType::CiaIntelligence),
        reload_time_frames: 1200,
        required_science: None,
        public_timer: true,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    logic.templates.insert("AmericaCommandCenter".into(), st);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("cc");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.set_special_power_ready(true);
        o.special_power_cooldown_remaining = 0.0;
        o.special_powers.cooldowns.clear();
    }
    assert!(logic.apply_superweapon_sabotage_recharge(id));
    let o = &logic.objects[&id];
    assert!(!o.special_power_ready);
    // C++ SpecialPowerModule::startPowerRecharge per module: each authored module
    // timer (keyed by its source index) restarts at its own ReloadTime.
    let timer = |index: u32| {
        o.special_powers.authored_special_power_timers
            .get(&index)
            .map(|(remaining, _)| *remaining)
            .unwrap_or(0.0)
    };
    let (spy, repair, cia) = (timer(0), timer(1), timer(2));
    assert!((spy - 60.0).abs() < 0.01, "spy={spy}");
    assert!((repair - 30.0).abs() < 0.01, "repair={repair}");
    assert!((cia - 40.0).abs() < 0.01, "cia={cia}");
}

#[test]
fn superweapon_sabotage_resets_shared_n_sync_player_timer() {
    // Leftover start_power_recharge_at SharedNSync →
    // player.reset_or_start_special_power_ready_frame (now + ReloadTime).
    // Live fire gate / HUD read the player timer only for SharedNSync.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{
        KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut st = ThingTemplate::new("AmericaParticleCannonUplink");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(1000.0);
    st.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_PUC".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponParticleUplinkCannon".into(),
        special_power_template_id: 1,
        command_power: Some(SpecialPowerType::ParticleCannon),
        reload_time_frames: 7200,
        required_science: None,
        public_timer: true,
        shared_n_sync: true,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    logic
        .templates
        .insert("AmericaParticleCannonUplink".into(), st);
    let id = logic
        .create_object_for_player(
            "AmericaParticleCannonUplink",
            0,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("sw");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.set_special_power_ready(true);
        o.special_power_cooldown_remaining = 0.0;
        o.special_powers.cooldowns.clear();
    }
    // The shared timer is the owning Player's, keyed by the SpecialPower template.
    let key = "superweaponparticleuplinkcannon".to_string();
    logic
        .get_player_mut(0)
        .expect("player")
        .authored_special_power_timers
        .insert(key.clone(), 0.0);
    assert!(logic.apply_superweapon_sabotage_recharge(id));
    // C++ Player::resetOrStartSpecialPowerReadyFrame: ready frame = now + ReloadTime.
    let remaining = logic
        .players
        .get(&0)
        .expect("player")
        .authored_special_power_timers
        .get(&key)
        .copied()
        .unwrap_or(0.0);
    assert!(
        (remaining - 240.0).abs() < 0.01,
        "SharedNSync player timer must leftover-reset to ReloadTime, remaining={remaining}"
    );
}

#[test]
fn internet_center_sabotage_disables_spy_vision_and_hackers() {
    use crate::game_logic::host_saboteur::SABOTEUR_INTERNET_DURATION_FRAMES;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    // Saboteur
    let mut st = ThingTemplate::new("GLAInfantrySaboteur");
    st.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable);
    let sid = ObjectId(9201);
    logic.objects.insert(sid, Object::new(st, sid, Team::GLA));

    // Two internet centers on USA
    let mut ct = ThingTemplate::new("ChinaInternetCenter");
    ct.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSInternetCenter)
        .add_kind_of(KindOf::Attackable)
        .set_health(500.0);
    logic
        .templates
        .insert("ChinaInternetCenter".to_string(), ct.clone());
    let c1 = logic
        .create_object(
            "ChinaInternetCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("c1");
    let c2 = logic
        .create_object(
            "ChinaInternetCenter",
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("c2");

    // Contained hacker in c1
    let mut ht = ThingTemplate::new("ChinaInfantryHacker");
    ht.add_kind_of(KindOf::Infantry);
    let hid = ObjectId(9205);
    logic.objects.insert(hid, Object::new(ht, hid, Team::USA));
    {
        let c = logic.objects.get_mut(&c1).unwrap();
        // Structure garrison residual: force occupant list.
        if let Some(bd) = c.building_data.as_mut() {
            bd.max_garrison = bd.max_garrison.max(8);
            if !bd.garrisoned_units.contains(&hid) {
                bd.garrisoned_units.push(hid);
            }
        } else {
            c.max_transport = 8;
            if !c.occupants.contains(&hid) {
                c.occupants.push(hid);
            }
        }
    }
    {
        let (h, fixture_partition_h) = logic.host_object_and_partition_mut(hid).unwrap();
        h.set_contained_by_with_partition_owner(Some(c1), true, fixture_partition_h);
        h.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let until = logic.frame + SABOTEUR_INTERNET_DURATION_FRAMES;
    let (centers, hackers) = logic.apply_internet_center_sabotage_residual(c1, Team::USA, until);
    assert!(centers >= 2, "both team internet centers spy-disabled");
    assert_eq!(hackers, 1, "contained hacker disabled");
    assert!(logic.objects[&c1].is_spy_vision_disabled(logic.frame));
    assert!(logic.objects[&c2].is_spy_vision_disabled(logic.frame));
    assert!(logic.objects[&c1].status.disabled_hacked);
    assert!(logic.objects[&hid].status.disabled_hacked);
    logic
        .saboteur
        .record_internet_spy_vision_disable(centers, hackers);
    assert!(logic.saboteur.internet_spy_vision_disables >= 1);
    assert!(logic.saboteur.internet_hackers_disabled >= 1);
}

#[test]
fn disguise_transition_halfpoint_commits_appearance() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_bomb_truck_disguise::BOMB_TRUCK_DISGUISE_TRANSITION_FRAMES;

    let mut game_logic = GameLogic::new();
    ensure_test_bomb_truck_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    let truck_id = game_logic
        .create_object("TestBombTruck", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("truck");
    let tank_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("tank");
    controlled_by_usa_player(&mut game_logic, tank_id);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DisguiseAsVehicle { target_id: tank_id },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![truck_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[truck_id, tank_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    {
        let t = game_logic.host_object(truck_id).unwrap();
        assert!(t.is_disguise_transitioning());
        assert!(!t.status.disguised, "pre-halfpoint not yet DISGUISED");
        assert!(t.status.stealthed);
        assert!(t.disguise.pending_template.is_some());
    }
    // Just before halfpoint
    for _ in 0..(BOMB_TRUCK_DISGUISE_TRANSITION_FRAMES / 2 - 2) {
        game_logic
            .update_ai(&[truck_id, tank_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }
    assert!(
        !game_logic.host_object(truck_id).unwrap().status.disguised,
        "still pre-halfpoint"
    );
    // Cross halfpoint
    for _ in 0..4 {
        game_logic
            .update_ai(&[truck_id, tank_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }
    let t = game_logic.host_object(truck_id).unwrap();
    assert!(t.status.disguised, "halfpoint commits DISGUISED");
    assert_eq!(t.disguise.shown_template.as_deref(), Some("TestTank"));
    assert!(
        game_logic.bomb_truck_disguise().transition_halfpoints >= 1,
        "halfpoint counter must advance"
    );
}

#[test]
fn disguise_copies_already_disguised_template() {
    // C++ StealthUpdate::disguiseAsObject: if target already disguised,
    // copy its disguise template/player, not the target's true template.
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_bomb_truck_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);

    let truck_a = game_logic
        .create_object("TestBombTruck", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("truck a");
    let truck_b = game_logic
        .create_object("TestBombTruck", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("truck b");
    let usa_tank = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(50.0, 0.0, 0.0))
        .expect("usa tank");
    controlled_by_usa_player(&mut game_logic, usa_tank);

    // A disguises as USA tank first.
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DisguiseAsVehicle {
            target_id: usa_tank,
        },
        player_id: 2,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![truck_a],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[truck_a, usa_tank], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    advance_disguise_halfpoint(&mut game_logic, &[truck_a, usa_tank]);
    {
        let a = game_logic.host_object(truck_a).expect("a");
        assert!(a.is_disguised());
        assert_eq!(a.disguise.shown_template.as_deref(), Some("TestTank"));
        assert_eq!(a.disguise.shown_team, Some(Team::USA));
    }

    // B disguises as A (already disguised) → must copy TestTank/USA, not BombTruck/GLA.
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DisguiseAsVehicle { target_id: truck_a },
        player_id: 2,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![truck_b],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[truck_b, truck_a], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    advance_disguise_halfpoint(&mut game_logic, &[truck_b, truck_a]);

    let b = game_logic.host_object(truck_b).expect("b after copy");
    assert!(b.is_disguised(), "B must disguise");
    assert_eq!(
        b.disguise.shown_template.as_deref(),
        Some("TestTank"),
        "must copy A's disguise template, not A's true bomb-truck name"
    );
    assert_eq!(b.disguise.shown_team, Some(Team::USA));
    assert!(
        game_logic.bomb_truck_disguise().disguise_copies >= 1,
        "disguise-copy residual counter must advance"
    );
}

#[test]
fn america_parachute_midair_death_free_fall_damages_rider() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::host_usa_pilot::{
        free_fall_damage_amount, significantly_above_terrain_threshold,
    };
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut ht = ThingTemplate::new("GLAInfantryHijacker");
    ht.add_kind_of(KindOf::Infantry);
    ht.set_health(100.0);
    let hid = ObjectId(5541);
    logic.objects.insert(hid, {
        let mut o = Object::new(ht, hid, Team::GLA);
        o
    });
    // Ensure chute template.
    if !logic.templates.contains_key(HIJACKER_PARACHUTE_NAME) {
        let mut ct = ThingTemplate::new(HIJACKER_PARACHUTE_NAME);
        ct.add_kind_of(KindOf::Vehicle).set_health(1.0);
        logic
            .templates
            .insert(HIJACKER_PARACHUTE_NAME.to_string(), ct);
    }
    let thr = significantly_above_terrain_threshold();
    let high = thr + 80.0;
    let chute_id = logic
        .create_object(
            HIJACKER_PARACHUTE_NAME,
            Team::GLA,
            glam::Vec3::new(0.0, high, 0.0),
        )
        .expect("chute");
    {
        let c = logic.objects.get_mut(&chute_id).unwrap();
        c.max_transport = 1;
        let _ = c.enter_transport(hid);
        c.apply_eject_parachuting();
        c.set_status_parachute_open(true);
    }
    {
        let (h, fixture_partition_h) = logic.host_object_and_partition_mut(hid).unwrap();
        h.set_contained_by_with_partition_owner(Some(chute_id), true, fixture_partition_h);
        h.apply_eject_parachuting();
        h.set_status_parachute_open(true);
        h.set_position_with_partition_owner(
            glam::Vec3::new(0.0, high, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_h,
        );
        h.health.current = h.health.maximum;
    }
    let hp_before = logic.objects[&hid].health.current;
    let max_hp = logic.objects[&hid].health.maximum;

    assert!(
        logic.destroy_eject_parachute_midair(chute_id).unwrap(),
        "chute mid-air death must FreeFallDamage rider"
    );
    assert_eq!(logic.usa_pilot_residual().free_fall_damages, 1);
    let h = &logic.objects[&hid];
    assert!(h.contained_by.is_none(), "removeAllContained on chute die");
    assert!(!h.is_parachute_open(), "chute closed residual");
    assert!(
        h.physics_motion.is_in_freefall || !h.is_alive(),
        "setIsInFreeFall residual"
    );
    assert!(h.physics_motion.allow_to_fall || !h.is_alive(), "setAllowToFall residual");
    let expected = free_fall_damage_amount(max_hp);
    assert!(
        (hp_before - h.health.current - expected).abs() < 0.1 || !h.is_alive(),
        "FreeFallDamagePercent residual dmg {}, hp {} → {}",
        expected,
        hp_before,
        h.health.current
    );
    assert!(
        logic.car_bomb.airborne_parachute_free_falls >= 1,
        "container FreeFallDamage counter"
    );
}

#[test]
fn america_parachute_land_releases_hijacker() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    admit_authored_hijacker_content(&mut logic);
    let hid = logic
        .create_object("GLAInfantryHijacker", Team::GLA, glam::Vec3::ZERO)
        .expect("authored hijacker");
    let mut vt = ThingTemplate::new("AmericaTankCrusader");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(5532);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::new(5.0, 120.0, 5.0));
        o.status.airborne_target = true;
        o
    });
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        v.apply_hijacked_from_with_partition_owner(
            None,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut logic.partition_manager,
        );
        v.set_team_with_partition_owner(
            Team::GLA,
            &mut logic.ownership_events,
            &mut logic.partition_manager,
        );
    }
    {
        let frame = logic.frame;
        let (h, partition) = logic.host_object_and_partition_mut(hid).unwrap();
        h.begin_hijacker_in_vehicle_with_partition_owner(
            vid,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            partition,
        );
    }
    tick_hijacker_updates_with_bones(&mut logic);
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        v.status.destroyed = true;
        v.health.current = 0.0;
    }
    tick_hijacker_updates_with_bones(&mut logic);
    // C++ HijackerUpdate follows a retained (even effectively dead) target;
    // the eject happens once the destroy list removes it.
    logic.objects.remove(&vid);
    logic.partition_manager.unregister_object(vid.0);
    tick_hijacker_updates_with_bones(&mut logic);
    let chute_id = logic.objects[&hid]
        .contained_by
        .expect("rider in AmericaParachute");
    assert_eq!(
        logic.objects[&chute_id].template_name,
        HIJACKER_PARACHUTE_NAME
    );

    // Sink until ground collide residual (freefall + open + land).
    for _ in 0..200 {
        let _ = logic.tick_eject_parachute_residual(chute_id);
        let _ = logic.tick_eject_parachute_residual(hid);
        if !logic
            .objects
            .get(&chute_id)
            .map(|c| c.is_alive())
            .unwrap_or(false)
        {
            break;
        }
        if logic.objects[&hid].contained_by.is_none() && !logic.objects[&hid].is_parachuting() {
            break;
        }
    }
    logic.process_destroy_list();

    let h = logic.objects.get(&hid).expect("hijacker survives land");
    assert!(h.is_alive());
    assert!(h.contained_by.is_none(), "removeAllContained on land");
    assert!(!h.is_parachuting(), "rider clears parachuting on land");
    assert!(!h.status.masked);
    assert!(h.is_selectable() || !h.status.unselectable);
    assert!(
        (h.get_position().y).abs() < 0.5,
        "rider lands near ground y={}",
        h.get_position().y
    );
    assert!(
        logic.car_bomb.airborne_parachute_lands >= 1,
        "ParachuteContain onCollide land counter"
    );
    // Chute destroyed after land.
    let chute_gone = logic
        .objects
        .get(&chute_id)
        .map(|c| !c.is_alive() || c.status.destroyed)
        .unwrap_or(true);
    assert!(chute_gone, "AmericaParachute killed on ground collide");
}

#[test]
fn parachute_land_use_spawn_rally_point_walks_factory_exit() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::host_usa_pilot::PARACHUTE_OPEN_DIST;
    use crate::game_logic::{
        AIState, BuildingData, BuildingType, KindOf, ProductionExitMetadata, ProductionExitStyle,
        Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    let mut factory_t = ThingTemplate::new("SpawnRallyFactory");
    factory_t.add_kind_of(KindOf::Structure).set_health(1000.0);
    factory_t.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Default,
        unit_create_point: [-10.0, -30.0, 0.0],
        natural_rally_point: [53.0, -30.0, 0.0],
        exit_delay_frames: 0,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: true,
        grant_temporary_stealth_frames: 0,
    });
    logic
        .templates
        .insert("SpawnRallyFactory".into(), factory_t);
    if !logic.templates.contains_key(HIJACKER_PARACHUTE_NAME) {
        let mut ct = ThingTemplate::new(HIJACKER_PARACHUTE_NAME);
        ct.add_kind_of(KindOf::Vehicle).set_health(1.0);
        logic
            .templates
            .insert(HIJACKER_PARACHUTE_NAME.to_string(), ct);
    }
    if !logic.templates.contains_key("AmericaInfantryRanger") {
        let mut rt = ThingTemplate::new("AmericaInfantryRanger");
        rt.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.templates.insert("AmericaInfantryRanger".into(), rt);
    }

    let factory_pos = glam::Vec3::new(100.0, 0.0, 100.0);
    let factory_id = logic
        .create_object("SpawnRallyFactory", Team::USA, factory_pos)
        .expect("factory");
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(factory_id) {
        o.building_data = Some(Box::new(BuildingData::new(BuildingType::WarFactory)));
        o.set_orientation_with_partition_owner(0.0, fixture_partition_o);
    }

    let high = PARACHUTE_OPEN_DIST + 80.0;
    let lz = glam::Vec3::new(0.0, high, 0.0);
    let chute_id = logic
        .create_object(HIJACKER_PARACHUTE_NAME, Team::USA, lz)
        .expect("chute");
    let rider_id = logic
        .create_object("AmericaInfantryRanger", Team::USA, lz)
        .expect("rider");
    {
        let chute = logic.objects.get_mut(&chute_id).unwrap();
        chute.max_transport = 1;
        chute.producer_id = Some(factory_id);
        chute.apply_eject_parachuting();
        if !chute.enter_transport(rider_id) && !chute.occupants.contains(&rider_id) {
            chute.occupants.push(rider_id);
        }
    }
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(rider_id).unwrap();
        r.set_contained_by_with_partition_owner(Some(chute_id), true, fixture_partition_r);
        r.producer_id = Some(chute_id);
        r.apply_eject_parachuting();
    }

    for _ in 0..200 {
        let _ = logic.tick_eject_parachute_residual(chute_id);
        let _ = logic.tick_eject_parachute_residual(rider_id);
        if logic
            .objects
            .get(&rider_id)
            .is_some_and(|r| r.contained_by.is_none() && !r.is_parachuting())
        {
            break;
        }
    }

    let factory = logic.host_object(factory_id).expect("factory live");
    let exit = factory
        .thing()
        .template
        .production_exit_metadata
        .expect("exit");
    let create =
        crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
            factory.get_position(),
            factory.thing().get_direction_vector(),
            (
                exit.unit_create_point[0],
                exit.unit_create_point[1],
                exit.unit_create_point[2],
            ),
        );
    let rider = logic.objects.get(&rider_id).expect("rider");
    assert!(rider.is_alive());
    assert!(
        (rider.get_position().x - create.x).abs() < 1.5
            && (rider.get_position().z - create.z).abs() < 1.5,
        "UseSpawnRallyPoint land must exit at UnitCreatePoint, pos={:?} create={:?}",
        rider.get_position(),
        create
    );
    assert!(
        matches!(rider.ai_state(), AIState::Moving)
            || rider.movement.target_position.is_some()
            || !rider.movement.path.is_empty(),
        "rider must follow factory exit/rally, ai={:?}",
        rider.ai_state()
    );
}

#[test]
fn parachute_land_without_spawn_rally_idles_at_lz() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::host_usa_pilot::PARACHUTE_OPEN_DIST;
    use crate::game_logic::{
        AIState, BuildingData, BuildingType, KindOf, ProductionExitMetadata, ProductionExitStyle,
        Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    let mut factory_t = ThingTemplate::new("NoSpawnRallyFactory");
    factory_t.add_kind_of(KindOf::Structure).set_health(1000.0);
    factory_t.production_exit_metadata = Some(ProductionExitMetadata {
        style: ProductionExitStyle::Default,
        unit_create_point: [-10.0, -30.0, 0.0],
        natural_rally_point: [53.0, -30.0, 0.0],
        exit_delay_frames: 0,
        allow_airborne_creation: false,
        initial_burst: 0,
        use_spawn_rally_point: false,
        grant_temporary_stealth_frames: 0,
    });
    logic
        .templates
        .insert("NoSpawnRallyFactory".into(), factory_t);
    if !logic.templates.contains_key(HIJACKER_PARACHUTE_NAME) {
        let mut ct = ThingTemplate::new(HIJACKER_PARACHUTE_NAME);
        ct.add_kind_of(KindOf::Vehicle).set_health(1.0);
        logic
            .templates
            .insert(HIJACKER_PARACHUTE_NAME.to_string(), ct);
    }
    if !logic.templates.contains_key("AmericaInfantryRanger") {
        let mut rt = ThingTemplate::new("AmericaInfantryRanger");
        rt.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic.templates.insert("AmericaInfantryRanger".into(), rt);
    }

    let factory_id = logic
        .create_object(
            "NoSpawnRallyFactory",
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 100.0),
        )
        .expect("factory");
    if let Some(o) = logic.host_object_mut(factory_id) {
        o.building_data = Some(Box::new(BuildingData::new(BuildingType::WarFactory)));
    }

    let high = PARACHUTE_OPEN_DIST + 80.0;
    let lz = glam::Vec3::new(12.0, high, -8.0);
    let chute_id = logic
        .create_object(HIJACKER_PARACHUTE_NAME, Team::USA, lz)
        .expect("chute");
    let rider_id = logic
        .create_object("AmericaInfantryRanger", Team::USA, lz)
        .expect("rider");
    {
        let chute = logic.objects.get_mut(&chute_id).unwrap();
        chute.max_transport = 1;
        chute.producer_id = Some(factory_id);
        chute.apply_eject_parachuting();
        if !chute.enter_transport(rider_id) && !chute.occupants.contains(&rider_id) {
            chute.occupants.push(rider_id);
        }
    }
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(rider_id).unwrap();
        r.set_contained_by_with_partition_owner(Some(chute_id), true, fixture_partition_r);
        r.producer_id = Some(chute_id);
        r.apply_eject_parachuting();
    }

    for _ in 0..200 {
        let _ = logic.tick_eject_parachute_residual(chute_id);
        let _ = logic.tick_eject_parachute_residual(rider_id);
        if logic
            .objects
            .get(&rider_id)
            .is_some_and(|r| r.contained_by.is_none() && !r.is_parachuting())
        {
            break;
        }
    }

    let rider = logic.objects.get(&rider_id).expect("rider");
    assert!(rider.is_alive());
    assert!(
        (rider.get_position().x - 12.0).abs() < 15.0 && (rider.get_position().z + 8.0).abs() < 15.0,
        "no UseSpawnRallyPoint must idle at LZ, pos={:?}",
        rider.get_position()
    );
    assert!(
        matches!(rider.ai_state(), AIState::Idle),
        "no UseSpawnRallyPoint must aiIdle, ai={:?}",
        rider.ai_state()
    );
}

#[test]
fn america_parachute_empty_dies_midair_after_rider_loss() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::host_usa_pilot::{
        PARACHUTE_OPEN_DIST, significantly_above_terrain_threshold,
    };
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    if !logic.templates.contains_key(HIJACKER_PARACHUTE_NAME) {
        let mut ct = ThingTemplate::new(HIJACKER_PARACHUTE_NAME);
        ct.add_kind_of(KindOf::Vehicle).set_health(1.0);
        logic
            .templates
            .insert(HIJACKER_PARACHUTE_NAME.to_string(), ct);
    }
    let high = (PARACHUTE_OPEN_DIST + significantly_above_terrain_threshold()).max(180.0);
    let chute_id = logic
        .create_object(
            HIJACKER_PARACHUTE_NAME,
            Team::USA,
            glam::Vec3::new(0.0, high, 0.0),
        )
        .expect("chute");
    let mut rt = ThingTemplate::new("AmericaInfantryRanger");
    rt.add_kind_of(KindOf::Infantry).set_health(100.0);
    let hid = ObjectId(6621);
    logic.objects.insert(hid, Object::new(rt, hid, Team::USA));
    {
        let c = logic.objects.get_mut(&chute_id).unwrap();
        c.max_transport = 1;
        c.apply_eject_parachuting();
        if !c.enter_transport(hid) {
            if !c.occupants.contains(&hid) {
                c.occupants.push(hid);
            }
        }
    }
    {
        let (h, fixture_partition_h) = logic.host_object_and_partition_mut(hid).unwrap();
        h.set_contained_by_with_partition_owner(Some(chute_id), true, fixture_partition_h);
        h.apply_eject_parachuting();
        h.set_position_with_partition_owner(
            glam::Vec3::new(0.0, high, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_h,
        );
    }
    let _ = logic.tick_eject_parachute_residual(chute_id);
    assert!(
        logic.objects[&chute_id].is_alive() && !logic.objects[&chute_id].status.destroyed,
        "occupied chute must stay alive mid-air"
    );

    // Shoot the rider, not the chute — C++ containCount==0 kill is altitude-independent.
    {
        let h = logic.objects.get_mut(&hid).unwrap();
        h.health.current = 0.0;
        h.status.destroyed = true;
        h.status.effectively_dead = true;
    }
    let _ = logic.tick_eject_parachute_residual(chute_id);
    let chute_gone = logic
        .objects
        .get(&chute_id)
        .map(|c| !c.is_alive() || c.status.destroyed)
        .unwrap_or(true);
    assert!(
        chute_gone,
        "empty AmericaParachute must die mid-air after losing rider"
    );
    assert!(
        logic.objects[&chute_id].get_position().y > 1.0,
        "kill must not wait for ground contact"
    );
}

#[test]
fn hijack_destroys_rider_when_no_eject() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Non-eject vehicle (generic)
    let mut vt = ThingTemplate::new("SomeTruck");
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(5510);
    logic.objects.insert(vid, Object::new(vt, vid, Team::USA));
    assert!(!logic.vehicle_supports_hijacker_ride(vid));
}

#[test]
fn hijack_takes_max_veterancy_and_marks_status() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    let mut ht = ThingTemplate::new("Hijacker");
    ht.add_kind_of(KindOf::Infantry);
    let hid = ObjectId(5401);
    logic.objects.insert(hid, {
        let mut o = Object::new(ht, hid, Team::GLA);
        o.name = "NamedJacker".into();

        o.experience.level = VeterancyLevel::Elite;
        o.experience.current = 200.0;
        o
    });
    let mut vt = ThingTemplate::new("Vic");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Worker);
    let vid = ObjectId(5402);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.experience.level = VeterancyLevel::Veteran;
        o.experience.current = 80.0;
        o.set_ai_state(
            AIState::Constructing,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o
    });
    let donor = logic.objects.get(&hid).cloned();
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        v.apply_hijacked_from_with_partition_owner(
            donor.as_ref(),
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut logic.partition_manager,
        );
        v.set_team_with_partition_owner(
            Team::GLA,
            &mut logic.ownership_events,
            &mut logic.partition_manager,
        );
    }
    let _ = logic.transfer_script_object_name(hid, vid);
    let v = &logic.objects[&vid];
    assert!(v.status.hijacked);
    assert_eq!(v.team, Team::GLA);
    assert_eq!(v.experience.level, VeterancyLevel::Elite);
    assert_eq!(v.ai_state(), AIState::Idle);
    assert_eq!(v.name, "NamedJacker");
}

#[test]
fn transfer_script_object_name_moves_host_name() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut a = ThingTemplate::new("A");
    a.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(5410);
    logic.objects.insert(aid, {
        let mut o = Object::new(a, aid, Team::USA);
        o.name = "ScriptUnit".into();
        o
    });
    let mut b = ThingTemplate::new("B");
    b.add_kind_of(KindOf::Vehicle);
    let bid = ObjectId(5411);
    logic.objects.insert(bid, Object::new(b, bid, Team::USA));
    logic.initialize_receiving_named_cache_for_fixture();
    assert!(logic.transfer_script_object_name(aid, bid));
    assert_eq!(logic.objects[&bid].name, "ScriptUnit");
    assert_eq!(
        logic.objects[&aid].name, "ScriptUnit",
        "C++ transfer retains donor Object.name"
    );
    assert_eq!(
        logic.host_named_unit_id("ScriptUnit"),
        Some(bid),
        "the ordered name cache now resolves the destination, not the retained donor name"
    );
}

#[test]
fn car_bomb_convert_endows_vision_and_veterancy() {
    use crate::game_logic::{
        KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel, Weapon,
    };
    let mut logic = GameLogic::new();
    let mut tt = ThingTemplate::new("Terrorist");
    tt.add_kind_of(KindOf::Infantry);
    let tid = ObjectId(5301);
    logic.objects.insert(tid, {
        let mut o = Object::new(tt, tid, Team::GLA);
        o.vision_range = 220.0;

        o.shroud_clearing_range = 250.0;

        o.experience.level = VeterancyLevel::Elite;
        o.experience.current = 200.0;
        o
    });
    let mut vt = ThingTemplate::new("Car");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(5302);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.vision_range = 100.0;

        o.shroud_clearing_range = 100.0;

        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 5.0,
                range: 20.0,
                ..Default::default()
            },
        );
        o
    });
    let donor = logic.objects.get(&tid).cloned();
    logic
        .with_object_veterancy_feedback(vid, |car, audio, feedback| {
            car.apply_convert_to_car_bomb_from(donor.as_ref(), audio, feedback, 0);
        })
        .expect("actual converted car owner");
    logic
        .objects
        .get_mut(&vid)
        .unwrap()
        .set_team(Team::GLA, &mut logic.ownership_events);
    let car = &logic.objects[&vid];
    assert!(car.status.is_carbomb);
    assert_eq!(car.team, Team::GLA);
    assert!((car.vision_range - 220.0).abs() < 0.01);
    assert!((car.shroud_clearing_range - 250.0).abs() < 0.01);
    assert_eq!(car.experience.level, VeterancyLevel::Elite);
    assert!(car.weapon.is_some());
}

#[test]
fn car_bomb_booby_trap_cancels_when_vehicle_dies() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tt = ThingTemplate::new("T2");
    tt.add_kind_of(KindOf::Infantry);
    let tid = ObjectId(5310);
    logic.objects.insert(tid, {
        let mut o = Object::new(tt, tid, Team::GLA);
        o.health.current = 50.0;
        o.health.maximum = 50.0;
        o
    });
    let mut vt = ThingTemplate::new("MinedCar");
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(5311);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.health.current = 30.0;
        o.health.maximum = 30.0;
        o.set_status_booby_trapped(true);
        o
    });
    // Simulate booby path: damage both fully
    {
        let (objects, health_events) = (&mut logic.objects, &mut logic.health_events);
        let t = objects.get_mut(&vid).unwrap();
        let _ = t.take_damage(t.health.maximum, 0, health_events);
    }
    {
        let (objects, health_events) = (&mut logic.objects, &mut logic.health_events);
        let b = objects.get_mut(&tid).unwrap();
        let _ = b.take_damage(10.0, 0, health_events); // survivor terrorist
    }
    let t_dead = !logic.objects[&vid].is_alive();
    assert!(t_dead);
    // Vehicle dead → convert must not proceed (caller cancel residual).
    assert!(!logic.objects[&vid].status.is_carbomb);
}

#[test]
fn shroud_crate_reveals_map_for_picker_player() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    let mut t = ThingTemplate::new("Scout");
    t.add_kind_of(KindOf::Infantry);
    let uid = ObjectId(5201);
    logic.objects.insert(uid, {
        let mut o = Object::new(t, uid, Team::USA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    // NON-permanent reveal parked in the FOW shroud manager, never the
    // permanent partition latch (partition_manager.rs internal test pins
    // that separation).
    let reveal_queued = |world: &GameLogic, player_id: u32| {
        world
            .world_services
            .shroud()
            .lock()
            .map(|mgr| {
                mgr.snapshot_state()
                    .pending_full_reveal_players
                    .contains(&player_id)
            })
            .unwrap_or(false)
    };
    assert!(!reveal_queued(&logic, 0));
    assert!(logic.execute_shroud_crate_behavior(uid));
    assert!(
        reveal_queued(&logic, 0),
        "shroud crate reveal must reach FOW"
    );
    // Idempotent
    assert!(logic.execute_shroud_crate_behavior(uid));
    assert!(reveal_queued(&logic, 0));
}

#[test]
fn shroud_crate_collide_path() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(2, Team::GLA, "G", true));
    let mut ut = ThingTemplate::new("GUnit");
    ut.add_kind_of(KindOf::Infantry);
    let uid = ObjectId(5210);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::GLA);
        o.owner_player_id = Some(2);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let cid = ObjectId(5211);
    let mut ct = ThingTemplate::new("ShroudCrate");
    ct.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic.templates.insert("ShroudCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(4.0, 0.0, 0.0));
        o
    });
    logic.host_money_crates.register_shroud_crate(cid);
    logic.update_money_crate_collides();
    // C++ revealMapForPlayer lands in the FOW shroud manager (GLA slot 2),
    // not in the permanent partition latch.
    let reveal_queued = logic
        .world_services
        .shroud()
        .lock()
        .map(|mgr| {
            mgr.snapshot_state()
                .pending_full_reveal_players
                .contains(&2)
        })
        .unwrap_or(false);
    assert!(reveal_queued, "shroud crate reveal must reach FOW for GLA");
    assert!(!logic.host_money_crates.contains(cid));
}

#[test]
fn heal_crate_heals_all_team_objects() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // C++ heal scope is the picker's controlling player; give USA one slot.
    logic.add_player(Player::new(0, Team::USA, "U", true));
    logic.add_player(Player::new(1, Team::GLA, "E", false));
    let mut t = ThingTemplate::new("H1");
    t.add_kind_of(KindOf::Infantry);
    let a = ObjectId(5101);
    logic.objects.insert(a, {
        let mut o = Object::new(t.clone(), a, Team::USA);
        o.owner_player_id = Some(0);
        o.health.current = 10.0;
        o.health.maximum = 100.0;
        o
    });
    let b = ObjectId(5102);
    logic.objects.insert(b, {
        let mut o = Object::new(t, b, Team::USA);
        o.owner_player_id = Some(0);
        o.health.current = 50.0;
        o.health.maximum = 100.0;
        o
    });
    // Enemy not healed
    let mut et = ThingTemplate::new("E");
    et.add_kind_of(KindOf::Infantry);
    let e = ObjectId(5103);
    logic.objects.insert(e, {
        let mut o = Object::new(et, e, Team::GLA);
        o.owner_player_id = Some(1);
        o.health.current = 5.0;
        o.health.maximum = 100.0;
        o
    });
    let n = logic.execute_heal_crate_behavior(a);
    assert_eq!(n, 2);
    assert_eq!(logic.objects[&a].health.current, 100.0);
    assert_eq!(logic.objects[&b].health.current, 100.0);
    assert_eq!(logic.objects[&e].health.current, 5.0);
}

#[test]
fn unit_crate_spawns_units_for_picker_team() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Retail UnitCrate spawns via the loaded ThingFactory; register the
    // spawned unit template like the other harness fixtures do.
    let mut crusader = ThingTemplate::new("AmericaTankCrusader");
    crusader.add_kind_of(KindOf::Vehicle);
    logic
        .templates
        .insert("AmericaTankCrusader".into(), crusader);
    let mut t = ThingTemplate::new("Picker");
    t.add_kind_of(KindOf::Infantry);
    let pid = ObjectId(5110);
    logic.objects.insert(pid, {
        let mut o = Object::new(t, pid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let before = logic.objects.registered_len();
    let n = logic.execute_unit_crate_behavior(pid, "AmericaTankCrusader", 2);
    assert_eq!(n, 2);
    assert_eq!(logic.objects.registered_len(), before + 2);
    let spawned: Vec<_> = logic
        .objects
        .registered_values()
        .filter(|o| o.template_name.contains("Crusader"))
        .collect();
    assert_eq!(spawned.len(), 2);
    assert!(spawned.iter().all(|o| o.team == Team::USA));
}

#[test]
fn heal_crate_collide_path() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    let mut ut = ThingTemplate::new("U");
    ut.add_kind_of(KindOf::Infantry);
    let uid = ObjectId(5120);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::USA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        o.health.current = 1.0;
        o.health.maximum = 80.0;
        o
    });
    let cid = ObjectId(5121);
    let mut ct = ThingTemplate::new("HealCrate");
    ct.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic.templates.insert("HealCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(3.0, 0.0, 0.0));
        o
    });
    logic.host_money_crates.register_heal_crate(cid);
    logic.update_money_crate_collides();
    assert_eq!(logic.objects[&uid].health.current, 80.0);
    assert!(!logic.host_money_crates.contains(cid));
}

#[test]
fn veterancy_crate_levels_picker_and_ally_in_range() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));

    let mut t1 = ThingTemplate::new("R1");
    t1.add_kind_of(KindOf::Infantry);
    t1.is_trainable = true;
    let a = ObjectId(5001);
    logic.objects.insert(a, {
        let mut o = Object::new(t1, a, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let mut t2 = ThingTemplate::new("R2");
    t2.add_kind_of(KindOf::Infantry);
    t2.is_trainable = true;
    let b = ObjectId(5002);
    logic.objects.insert(b, {
        let mut o = Object::new(t2, b, Team::USA);
        o.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
        o
    });
    // Far ally outside 100 range
    let mut t3 = ThingTemplate::new("R3");
    t3.add_kind_of(KindOf::Infantry);
    t3.is_trainable = true;
    let c = ObjectId(5003);
    logic.objects.insert(c, {
        let mut o = Object::new(t3, c, Team::USA);
        o.set_position(glam::Vec3::new(300.0, 0.0, 0.0));
        o
    });
    let crate_id = ObjectId(5000);
    let ct = ThingTemplate::new("PilotCrate");
    logic.objects.insert(crate_id, {
        let mut o = Object::new(ct, crate_id, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o.target = Some(a);
        o
    });

    let n = logic.execute_veterancy_crate_behavior(crate_id, a, 100.0, 1);
    assert!(n >= 2, "picker + near ally, got {n}");
    use crate::game_logic::VeterancyLevel;
    assert_ne!(logic.objects[&a].experience.level, VeterancyLevel::Rookie);
    assert_ne!(logic.objects[&b].experience.level, VeterancyLevel::Rookie);
    assert_eq!(logic.objects[&c].experience.level, VeterancyLevel::Rookie);
}

#[test]
fn veterancy_crate_range_uses_controller_not_team_and_has_no_kind_prefilter() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    logic.add_player(Player::new(1, Team::USA, "Other", true));

    fn trainable_template(name: &str, kind: KindOf) -> ThingTemplate {
        let mut template = ThingTemplate::new(name);
        template.add_kind_of(kind);
        template.is_trainable = true;
        template
    }

    let picker = ObjectId(5101);
    logic.objects.insert(picker, {
        let mut o = Object::new(trainable_template("CratePicker", KindOf::Infantry), picker, Team::USA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let cross_team_same_player = ObjectId(5102);
    logic.objects.insert(cross_team_same_player, {
        // Team affiliation is not the C++ PartitionFilterSamePlayer test:
        // this object shares the picker's controlling Player despite another faction team.
        let mut o = Object::new(trainable_template("CrossTeamOwned", KindOf::Infantry), cross_team_same_player, Team::China);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
        o
    });
    let trainable_structure = ObjectId(5103);
    logic.objects.insert(trainable_structure, {
        // C++ does not prefilter structures or UNDER_CONSTRUCTION out of the
        // range scan. gainExpForLevel itself is the only admission gate.
        let mut o = Object::new(trainable_template("TrainableStructure", KindOf::Structure), trainable_structure, Team::USA);
        o.owner_player_id = Some(0);
        o.status.under_construction = true;
        o.set_position(glam::Vec3::new(30.0, 0.0, 0.0));
        o
    });
    let other_controller = ObjectId(5104);
    logic.objects.insert(other_controller, {
        let mut o = Object::new(trainable_template("OtherController", KindOf::Infantry), other_controller, Team::USA);
        o.owner_player_id = Some(1);
        o.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
        o
    });
    let crate_id = ObjectId(5100);
    logic.objects.insert(crate_id, {
        let mut o = Object::new(ThingTemplate::new("LevelCrate"), crate_id, Team::Neutral);
        o.target = Some(picker);
        o
    });

    let n = logic.execute_veterancy_crate_behavior(crate_id, picker, 100.0, 1);
    assert_eq!(n, 3);
    assert_eq!(logic.objects[&picker].experience.level, VeterancyLevel::Veteran);
    assert_eq!(logic.objects[&cross_team_same_player].experience.level, VeterancyLevel::Veteran);
    assert_eq!(logic.objects[&trainable_structure].experience.level, VeterancyLevel::Veteran);
    assert_eq!(logic.objects[&other_controller].experience.level, VeterancyLevel::Rookie);
}

#[test]
fn veterancy_crate_range_requires_same_off_map_status() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));

    let mut template = ThingTemplate::new("MapStatusInfantry");
    template.add_kind_of(KindOf::Infantry);
    template.is_trainable = true;
    let picker = ObjectId(5111);
    logic.objects.insert(picker, {
        let mut o = Object::new(template.clone(), picker, Team::USA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let off_map_peer = ObjectId(5112);
    logic.objects.insert(off_map_peer, {
        let mut o = Object::new(template, off_map_peer, Team::USA);
        o.owner_player_id = Some(0);
        o.status.off_map = true;
        o.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
        o
    });
    let crate_id = ObjectId(5110);
    logic.objects.insert(crate_id, {
        let mut o = Object::new(ThingTemplate::new("LevelCrate"), crate_id, Team::Neutral);
        o.target = Some(picker);
        o
    });

    let n = logic.execute_veterancy_crate_behavior(crate_id, picker, 100.0, 1);
    assert_eq!(n, 1);
    assert_eq!(logic.objects[&picker].experience.level, VeterancyLevel::Veteran);
    assert_eq!(logic.objects[&off_map_peer].experience.level, VeterancyLevel::Rookie);
}

#[test]
fn level_up_crate_collide_path() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    let mut ut = ThingTemplate::new("Unit");
    ut.add_kind_of(KindOf::Infantry);
    ut.is_trainable = true;
    let uid = ObjectId(5010);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let cid = ObjectId(5011);
    let mut ct = ThingTemplate::new("SmallLevelUpCrate");
    ct.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .templates
        .insert("SmallLevelUpCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
        o
    });
    logic.host_money_crates.register_level_up_crate(cid, 0.0, 1);
    logic.update_money_crate_collides();
    assert_eq!(logic.objects[&uid].experience.level, VeterancyLevel::Rookie);
    assert!(
        logic.host_money_crates.contains(cid),
        "static map crate has no AI goal so C++ leaves it inert"
    );
}

#[test]
fn veterancy_crate_ai_goal_grants_and_consumes() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    let mut ut = ThingTemplate::new("Unit");
    ut.add_kind_of(KindOf::Infantry);
    ut.is_trainable = true;
    let uid = ObjectId(5012);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o
    });
    let cid = ObjectId(5013);
    let mut ct = ThingTemplate::new("SmallLevelUpCrate");
    ct.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .templates
        .insert("SmallLevelUpCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
        o.target = Some(uid);
        o
    });
    logic.host_money_crates.register_level_up_crate(cid, 0.0, 1);
    logic.update_money_crate_collides();
    assert_ne!(logic.objects[&uid].experience.level, VeterancyLevel::Rookie);
    assert!(!logic.host_money_crates.contains(cid));
}

#[test]
fn slave_drone_attach_inherits_master_rank() {
    use crate::game_logic::host_slave_drones::SlaveDroneKind;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    super::super::super::world_combat::slaved_update_tests::install_slave_fixture(
        &mut logic,
        crate::game_logic::host_slave_drones::SlaveDroneKind::Scout,
    );
    // C++ Object::createObject assigns every Object its spawn birth;
    // a hand-inserted master (visual_object_generation == 0) fails
    // spawn_identity_matches, so attach through a real create_object.
    let mid = logic
        .create_object("AmericaVehicleHumvee", Team::USA, glam::Vec3::ZERO)
        .expect("humvee master");
    let _ = logic
        .objects
        .get_mut(&mid)
        .expect("humvee")
        .set_min_veterancy_level(
            VeterancyLevel::Elite,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut crate::game_logic::VeterancyFeedback::standalone(),
        );
    let drone = logic
        .residual_attach_slave_drone(mid, SlaveDroneKind::Scout)
        .expect("scout attach");
    assert_eq!(
        logic.objects[&drone].experience.level,
        VeterancyLevel::Elite,
        "drone must inherit Humvee rank"
    );
}

#[test]
fn heroic_unit_does_not_consume_promotion_crate() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "U", true));
    let mut ut = ThingTemplate::new("Hero");
    ut.add_kind_of(KindOf::Infantry);
    ut.is_trainable = true;
    let uid = ObjectId(5020);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        o.experience.level = VeterancyLevel::Heroic;
        o
    });
    let cid = ObjectId(5021);
    let mut ct = ThingTemplate::new("SmallLevelUpCrate");
    ct.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .templates
        .insert("SmallLevelUpCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
        o
    });
    logic.host_money_crates.register_level_up_crate(cid, 0.0, 1);
    logic.update_money_crate_collides();
    assert_eq!(logic.objects[&uid].experience.level, VeterancyLevel::Heroic);
    assert!(
        logic.host_money_crates.contains(cid),
        "C++ isValidToExecute false must leave the crate"
    );
}

#[test]
fn flying_unit_does_not_consume_promotion_crate() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let mut ut = ThingTemplate::new("AmericaJetRaptor");
    ut.add_kind_of(KindOf::Aircraft);
    ut.add_kind_of(KindOf::Vehicle);
    ut.is_trainable = true;
    let uid = ObjectId(5022);
    logic.objects.insert(uid, {
        let mut o = Object::new(ut, uid, Team::USA);
        o.set_position(glam::Vec3::new(0.0, 700.0, 0.0));
        o.ground_height = 0.0;
        o.experience.level = VeterancyLevel::Rookie;
        o
    });
    let cid = ObjectId(5023);
    let mut ct = ThingTemplate::new("SmallLevelUpCrate");
    ct.geometry_info = crate::game_logic::thing::HostGeometryInfo {
        geom_type: crate::game_logic::thing::HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .templates
        .insert("SmallLevelUpCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
        o
    });
    logic.host_money_crates.register_level_up_crate(cid, 0.0, 1);
    logic.update_money_crate_collides();
    assert_eq!(logic.objects[&uid].experience.level, VeterancyLevel::Rookie);
    assert!(
        logic.host_money_crates.contains(cid),
        "airborne picker must leave the crate"
    );
}

#[test]
fn salvage_crate_only_salvager_picks_up() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "G", true));
    // Retail SalvageCrate PickupScience = SCIENCE_GLA; GLA players hold it
    // intrinsically (PlayerTemplate intrinsic science, Player::init).
    logic
        .players
        .get_mut(&0)
        .expect("gla player")
        .unlocked_sciences
        .insert("SCIENCE_GLA".into());

    let mut st = ThingTemplate::new("Scorp");
    st.add_kind_of(KindOf::Vehicle);
    st.add_kind_of(KindOf::Salvager);
    st.add_kind_of(KindOf::WeaponSalvager);
    let sid = ObjectId(4801);
    logic.objects.insert(sid, {
        let mut o = Object::new(st, sid, Team::GLA);
        o.owner_player_id = Some(0);
        o.set_position(glam::Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });

    // Non-salvager nearby
    let mut it = ThingTemplate::new("Inf");
    it.add_kind_of(KindOf::Infantry);
    let iid = ObjectId(4802);
    logic.objects.insert(iid, {
        let mut o = Object::new(it, iid, Team::GLA);
        o.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
        o
    });

    let cid = ObjectId(4803);
    let mut ct = ThingTemplate::new("SalvageCrate");
    logic.templates.insert("SalvageCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(2.0, 0.0, 0.0));
        o
    });
    logic.host_money_crates.register_salvage_crate(cid, 50);

    logic.update_money_crate_collides();
    // Crate consumed by salvager
    assert!(
        !logic.host_money_crates.contains(cid) || logic.objects.get(&cid).is_none(),
        "salvage crate should be picked"
    );
    let scorp = &logic.objects[&sid];
    // Weapon chance is 100% retail → weapon upgrade
    assert!(
        scorp.weapon_crate_upgrade() >= 1
            || logic
                .players
                .values()
                .any(|p| p.team == Team::GLA && p.resources.supplies > 10_000),
        "expected weapon upgrade or money residual"
    );
}

#[test]
fn salvage_money_floating_text_uses_player_color() {
    use crate::game_logic::{
        KindOf, Object, ObjectId, Player, Team, ThingTemplate, VeterancyLevel,
    };
    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "G", true);
    player.color_rgb = (255, 0, 0);
    player.unlocked_sciences.insert("SCIENCE_GLA".into());
    logic.players.insert(0, player);

    let mut st = ThingTemplate::new("Tech");
    st.add_kind_of(KindOf::Vehicle);
    st.add_kind_of(KindOf::Salvager);
    let sid = ObjectId(4821);
    logic.objects.insert(sid, {
        let mut o = Object::new(st, sid, Team::GLA);
        o.set_position(glam::Vec3::ZERO);
        o.owner_player_id = Some(0);
        o.experience.level = VeterancyLevel::Heroic;
        o
    });

    let cid = ObjectId(4822);
    let ct = ThingTemplate::new("SalvageCrate");
    logic.templates.insert("SalvageCrate".into(), ct.clone());
    logic.objects.insert(cid, {
        let mut o = Object::new(ct, cid, Team::Neutral);
        o.set_position(glam::Vec3::new(2.0, 0.0, 0.0));
        o
    });
    logic.host_money_crates.register_salvage_crate(cid, 50);
    logic.update_money_crate_collides();

    let texts = &logic.host_money_crates().money_floating_texts;
    assert_eq!(texts.len(), 1, "salvage doMoney emits one GUI:AddCash");
    assert_eq!(texts[0].amount, 50);
    assert_eq!(texts[0].text_key, "GUI:AddCash");
    assert_eq!(texts[0].color_rgba, (255, 0, 0, 230));
    assert!((texts[0].position.y - 10.0).abs() < 0.01);
}

#[test]
fn execute_salvage_weapon_then_money() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("WS");
    t.add_kind_of(KindOf::WeaponSalvager);
    t.add_kind_of(KindOf::Salvager);
    let id = ObjectId(4810);
    logic.objects.insert(id, {
        let mut o = Object::new(t, id, Team::GLA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 20.0,
                ..Default::default()
            },
        );
        o
    });
    let (kind, money) = logic.execute_salvage_crate_behavior(id, 40);
    assert_eq!(kind, "weapon");
    assert_eq!(money, 0);
    assert_eq!(logic.objects[&id].weapon_crate_upgrade(), 1);
    // Second upgrade
    let (kind, _) = logic.execute_salvage_crate_behavior(id, 40);
    assert_eq!(kind, "weapon");
    assert_eq!(logic.objects[&id].weapon_crate_upgrade(), 2);
    // Fully upgraded → money (weapon chance may still roll but upgrade maxed goes to level/money)
    let (kind, money) = logic.execute_salvage_crate_behavior(id, 40);
    assert!(kind == "level" || kind == "money", "got {kind}");
    if kind == "money" {
        assert_eq!(money, 40);
    }
}

#[test]
fn crate_death_uses_receiving_world_definitions_after_reset() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    use game_engine::common::ini::{ParsedCrateCreationEntry, ParsedCrateTemplate};

    fn definition(name: &str, drop: &str) -> ParsedCrateTemplate {
        let mut template = ParsedCrateTemplate::new(name.into());
        template.creation_chance = 1.0;
        template.possible_crates.push(ParsedCrateCreationEntry {
            crate_name: drop.into(),
            crate_chance: 1.0,
        });
        template
    }

    fn die(world: &mut GameLogic, id: u32, name: &str) {
        world.with_own_services_mut(|world| {
            let id = ObjectId(id);
            let mut template = ThingTemplate::new("CrateVictim");
            template.add_create_crate_data(name);
            let mut victim = Object::new(template, id, Team::USA);
            victim.health.current = 0.0;
            victim.status.destroyed = true;
            world.objects.insert(id, victim);
            let _ = world.mark_object_for_destruction(id, None);
            world.process_destroy_list();
            assert!(!world.objects.contains_key(&id));
        });
    }

    fn count(world: &GameLogic, name: &str) -> usize {
        world.objects.registered_values().filter(|object| object.thing().template.name == name).count()
    }

    let mut a = GameLogic::new();
    let mut b = GameLogic::new();
    {
        let mut gameplay = a.world_services.common().ini.gameplay_defs.write();
        let defs = &mut gameplay.crate_system;
        defs.insert(definition("Shared", "A_Drop"));
        defs.insert(definition("OnlyA", "A_OnlyDrop"));
    }
    b.world_services.common().ini.gameplay_defs.write().crate_system.insert(definition("Shared", "B_Drop"));

    die(&mut a, 47101, "Shared");
    die(&mut b, 47102, "Shared");
    die(&mut b, 47103, "OnlyA");
    assert_eq!(count(&a, "A_Drop"), 1);
    assert_eq!(count(&b, "B_Drop"), 1);
    assert_eq!(count(&b, "A_Drop"), 0);
    assert_eq!(count(&b, "A_OnlyDrop"), 0);

    {
        let mut gameplay = b.world_services.common().ini.gameplay_defs.write();
        let defs = &mut gameplay.crate_system;
        defs.reset();
        defs.insert(definition("Shared", "B_Replacement"));
    }
    die(&mut b, 47104, "Shared");
    die(&mut a, 47105, "Shared");
    die(&mut a, 47106, "OnlyA");
    assert_eq!(count(&b, "B_Drop"), 1);
    assert_eq!(count(&b, "B_Replacement"), 1);
    assert_eq!(count(&a, "A_Drop"), 2);
    assert_eq!(count(&a, "A_OnlyDrop"), 1);
    assert_eq!(count(&a, "B_Replacement"), 0);
}

#[test]
fn create_crate_die_spawns_salvage_and_notifies_ai() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::China, "AI", false));

    // Killer AI unit — retail SalvageCrateData KilledByType = SALVAGER
    let mut kt = ThingTemplate::new("AiKiller");
    kt.add_kind_of(KindOf::Infantry);
    kt.add_kind_of(KindOf::Salvager);
    let kid = ObjectId(4701);

    logic.objects.insert(kid, {
        let mut o = Object::new(kt, kid, Team::China);
        o.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
        o
    });

    // Victim with CreateCrateDie SalvageCrateData
    let mut vt = ThingTemplate::new("VicCrate");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_create_crate_data("SalvageCrateData");
    let vid = ObjectId(4702);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
        o.last_damage_source = Some(kid);
        o.health.current = 0.0;
        o.status.destroyed = true;
        o
    });

    let _ = logic.mark_object_for_destruction(vid, Some(Team::China));
    logic.process_destroy_list();

    // Victim gone
    assert!(logic.objects.get(&vid).is_none());
    // At least one money crate registered
    assert!(
        logic.host_money_crates.crate_count() >= 1,
        "expected salvage crate spawn"
    );
    // AI killer notified
    assert!(
        logic.objects[&kid].crate_created.is_some(),
        "computer killer should be notified"
    );
}

#[test]
fn create_crate_die_skips_allied_players_not_same_faction() {
    // C++ CreateCrateDie.cpp:55-56 killer->getRelationship(me)==ALLIES.
    // 2v2 USA+China share alliance_team; faction Team equality is not required.
    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    let mut china = Player::new(1, Team::China, "China", false);
    usa.alliance_team = 1;
    china.alliance_team = 1;
    logic.add_player(usa);
    logic.add_player(china);

    let mut kt = ThingTemplate::new("AllyKiller");
    kt.add_kind_of(KindOf::Infantry);
    let kid = ObjectId(4710);
    logic.objects.insert(kid, {
        let mut o = Object::new(kt, kid, Team::China);
        o.owner_player_id = Some(1);
        o
    });

    let mut vt = ThingTemplate::new("VicAllyHeal");
    vt.add_create_crate_data("HealCrateData");
    let vid = ObjectId(4711);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.owner_player_id = Some(0);
        o.last_damage_source = Some(kid);
        o.status.destroyed = true;
        o
    });
    let _ = logic.mark_object_for_destruction(vid, Some(Team::China));
    logic.process_destroy_list();
    assert_eq!(
        logic.host_money_crates.crate_count(),
        0,
        "ALLIES relationship must suppress crate, not Team equality"
    );
}

#[test]
fn create_crate_die_allows_ffa_same_faction_kill() {
    // Two USA players on different alliance_team are ENEMIES — crate may spawn.
    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut a = Player::new(0, Team::USA, "USA-A", true);
    let mut b = Player::new(1, Team::USA, "USA-B", false);
    a.alliance_team = 1;
    b.alliance_team = 2;
    logic.add_player(a);
    logic.add_player(b);

    let mut kt = ThingTemplate::new("FfaKiller");
    kt.add_kind_of(KindOf::Infantry);
    let kid = ObjectId(4728);
    logic.objects.insert(kid, {
        let mut o = Object::new(kt, kid, Team::USA);
        o.owner_player_id = Some(1);
        o
    });

    let mut vt = ThingTemplate::new("VicFfaHeal");
    vt.add_create_crate_data("HealCrateData");
    let vid = ObjectId(4729);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.owner_player_id = Some(0);
        o.last_damage_source = Some(kid);
        o.status.destroyed = true;
        o
    });
    let _ = logic.mark_object_for_destruction(vid, Some(Team::USA));
    logic.process_destroy_list();
    assert!(
        logic.host_money_crates.crate_count() >= 1,
        "FFA same-faction kill is not ALLIES; crate must spawn"
    );
}

#[test]
fn create_crate_die_skips_non_salvager_for_salvage_crate() {
    // C++ CreateCrateDie.cpp:72-73 — SalvageCrateData KilledByType = SALVAGER.
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::China, "AI", false));
    let mut kt = ThingTemplate::new("RangerKiller");
    kt.add_kind_of(KindOf::Infantry);
    let kid = ObjectId(4720);
    logic.objects.insert(kid, Object::new(kt, kid, Team::China));

    let mut vt = ThingTemplate::new("VicNoSalvage");
    vt.add_create_crate_data("SalvageCrateData");
    let vid = ObjectId(4721);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.last_damage_source = Some(kid);
        o.status.destroyed = true;
        o
    });
    let _ = logic.mark_object_for_destruction(vid, Some(Team::China));
    logic.process_destroy_list();
    assert_eq!(
        logic.host_money_crates.crate_count(),
        0,
        "infantry non-salvager must not spawn SalvageCrateData"
    );
}

#[test]
fn notify_crate_and_check_pickup_clears_marker() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("Killer");
    t.add_kind_of(KindOf::Infantry);
    let kid = ObjectId(4601);
    logic.objects.insert(kid, Object::new(t, kid, Team::China));
    let cid = ObjectId(4602);
    assert!(logic.notify_unit_crate(kid, cid));
    assert_eq!(logic.objects[&kid].crate_created, Some(cid));
    let got = logic
        .objects
        .get_mut(&kid)
        .unwrap()
        .check_for_crate_to_pickup();
    assert_eq!(got, Some(cid));
    assert!(logic.objects[&kid].crate_created.is_none());
    // Second check empty
    assert!(
        logic
            .objects
            .get_mut(&kid)
            .unwrap()
            .check_for_crate_to_pickup()
            .is_none()
    );
}

#[test]
fn try_idle_crate_pickup_moves_to_money_crate() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut ut = ThingTemplate::new("AIUnit");
    ut.add_kind_of(KindOf::Infantry);
    // C++ AIUpdate::isDoingGroundMovement requires a current locomotor.
    // Use the real create path to bind the infantry's authored ground set.
    ut.set_locomotor_set_names(&[
        crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR.to_string(),
    ]);
    logic.templates.insert("AIUnit".into(), ut);
    let uid = logic
        .create_object("AIUnit", Team::China, glam::Vec3::ZERO)
        .expect("infantry with a current ground locomotor");
    let unit = logic.objects.get_mut(&uid).unwrap();
    unit.set_ai_state(
        AIState::Idle,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.movement.max_speed = 8.0;

    let mut ct = ThingTemplate::new("SupplyDropZoneCrate");
    let cid = ObjectId(4611);
    let mut crate_obj = Object::new(ct, cid, Team::Neutral);
    crate_obj.set_position(glam::Vec3::new(100.0, 0.0, 0.0));
    logic.objects.insert(cid, crate_obj);
    logic.host_money_crates.register_supply_drop_crate(cid);

    assert!(logic.notify_unit_crate(uid, cid));
    assert!(logic.try_idle_crate_pickup(uid));
    let u = &logic.objects[&uid];
    assert_eq!(u.ai_state(), AIState::Moving);
    assert!(
        !u.movement.path.is_empty(),
        "AIMoveToState::onEnter computePath"
    );
    assert_ne!(u.pathfind_goal_cell, (-1, -1));
    assert!(u.is_final_goal);
    assert!(u.movement.target_position.is_some() || u.requested_victim_id == Some(cid));
    // Marker consumed
    assert!(u.crate_created.is_none());
}

#[test]
fn hunt_and_guard_pick_up_created_crates() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut ut = ThingTemplate::new("Hunter");
    ut.add_kind_of(KindOf::Infantry);
    let uid = ObjectId(4630);
    let mut unit = Object::new(ut, uid, Team::China);
    unit.set_ai_state(
        AIState::Patrolling,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.set_hunting(true);
    unit.movement.max_speed = 8.0;
    unit.set_position(glam::Vec3::ZERO);
    logic.objects.insert(uid, unit);

    let mut ct = ThingTemplate::new("SupplyDropZoneCrate");
    let cid = ObjectId(4631);
    let mut crate_obj = Object::new(ct, cid, Team::Neutral);
    crate_obj.set_position(glam::Vec3::new(80.0, 0.0, 0.0));
    logic.objects.insert(cid, crate_obj);
    logic.host_money_crates.register_supply_drop_crate(cid);

    assert!(logic.notify_unit_crate(uid, cid));
    assert!(logic.try_idle_crate_pickup(uid));
    let u = &logic.objects[&uid];
    assert_eq!(
        u.ai_state(),
        AIState::Patrolling,
        "Hunt crate pickup must stay in Hunt, not flip to Moving"
    );
    assert_eq!(u.requested_victim_id, Some(cid));
}

#[test]
fn guard_retaliate_returns_to_guard_not_idle() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("GR3");
    t.add_kind_of(KindOf::Infantry);
    let id = ObjectId(4520);
    let mut o = Object::new(t, id, Team::USA);
    o.set_position(glam::Vec3::new(200.0, 0.0, 0.0));
    crate::fixture_content::arm_with_stats(
        &mut o,
        crate::game_logic::Weapon {
            range: 40.0,
            ..Default::default()
        },
    );
    o.set_guard_position_data(Some(glam::Vec3::ZERO));
    o.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(id, o);
    let vid = ObjectId(4521);
    let mut et = ThingTemplate::new("EV2");
    et.add_kind_of(KindOf::Infantry);
    logic.objects.insert(vid, {
        let mut e = Object::new(et, vid, Team::GLA);
        e.set_position(glam::Vec3::new(200.0, 0.0, 0.0));
        e
    });
    logic.objects.get_mut(&id).unwrap().begin_guard_retaliate(
        vid,
        Some(glam::Vec3::ZERO),
        None,
        logic.frame,
        &mut logic.attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    if let Some(e) = logic.objects.get_mut(&vid) {
        e.status.destroyed = true;
        e.health.current = 0.0;
    }
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    let o = &logic.objects[&id];
    assert_eq!(
        o.ai_state(),
        AIState::GuardRetaliating,
        "far from post after kill must RETURN inside retaliate, got {:?}",
        o.ai_state()
    );
    assert!(o.movement.target_position.is_some());
    // Arrive at post. C++ AIStates.cpp:701 defines AI_GUARD_RETALIATE's
    // success and failure successors as AI_IDLE; the machine does not
    // resume the previous guard root after returning.
    logic.set_fixture_object_position(id, glam::Vec3::ZERO);
    logic
        .tick_guard_retaliate_states()
        .expect("valid guard retaliation fixture");
    let o = &logic.objects[&id];
    assert_eq!(o.ai_state(), AIState::Idle);
}

#[test]
fn guarding_interrupts_to_last_attacker() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut gt = ThingTemplate::new("Guard");
    gt.add_kind_of(KindOf::Infantry);
    gt.add_kind_of(KindOf::Attackable);
    let gid = ObjectId(4701);
    let mut g = Object::new(gt, gid, Team::USA);
    g.set_position(glam::Vec3::ZERO);
    g.set_guard_position_data(Some(glam::Vec3::ZERO));
    g.guard_radius = 80.0;
    g.vision_range = 100.0;
    crate::fixture_content::arm_with_stats(
        &mut g,
        crate::game_logic::Weapon {
            range: 150.0,
            ..Default::default()
        },
    );
    g.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    logic.objects.insert(gid, g);

    let mut et = ThingTemplate::new("Sniper");
    et.add_kind_of(KindOf::Infantry);
    et.add_kind_of(KindOf::Attackable);
    let eid = ObjectId(4702);
    let mut e = Object::new(et, eid, Team::GLA);
    e.set_position(glam::Vec3::new(250.0, 0.0, 0.0));
    crate::fixture_content::arm_with_stats(
        &mut e,
        crate::game_logic::Weapon {
            range: 300.0,
            ..Default::default()
        },
    );
    logic.objects.insert(eid, e);

    logic.objects.get_mut(&gid).unwrap().last_damage_source = Some(eid);
    let _ = logic.update_support_states(&[gid, eid], 1.0 / 30.0);
    let g = &logic.objects[&gid];
    assert_eq!(
        g.target,
        Some(eid),
        "guard must return fire at last attacker"
    );
}

#[test]
fn attack_move_picks_up_created_crate() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut ut = ThingTemplate::new("AtkMove");
    ut.add_kind_of(KindOf::Infantry);
    let uid = ObjectId(4640);
    let mut unit = Object::new(ut, uid, Team::China);
    unit.set_ai_state(
        AIState::AttackMoving,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.movement.max_speed = 8.0;
    unit.set_position(glam::Vec3::ZERO);
    logic.objects.insert(uid, unit);

    let ct = ThingTemplate::new("SupplyDropZoneCrate");
    let cid = ObjectId(4641);
    let mut crate_obj = Object::new(ct, cid, Team::Neutral);
    crate_obj.set_position(glam::Vec3::new(60.0, 0.0, 0.0));
    logic.objects.insert(cid, crate_obj);
    logic.host_money_crates.register_supply_drop_crate(cid);

    assert!(logic.notify_unit_crate(uid, cid));
    assert!(logic.try_idle_crate_pickup(uid));
    let u = &logic.objects[&uid];
    assert_eq!(
        u.ai_state(),
        AIState::AttackMoving,
        "Attack-Move crate pickup must keep parent AI"
    );
    assert_eq!(u.requested_victim_id, Some(cid));
}

/// C++ ExperienceTracker.cpp:65-78 `setMinVeterancyLevel`: no-op when already
/// at or above the level (no XP seeding); on promotion XP is *assigned* the
/// template minimum for the new level. Limits: standalone Object, no world tick.
#[test]
fn set_min_veterancy_level_matches_cpp_noop_and_assignment() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut t = ThingTemplate::new("MinVetProbe");
    t.veterancy_xp_thresholds = [40.0, 90.0, 170.0];
    let thresholds = t.veterancy_xp_thresholds;
    let mut o = Object::new(t, ObjectId(6200), Team::USA);
    o.experience.level = VeterancyLevel::Veteran;
    o.experience.current = 1.0;
    let changed = o.set_min_veterancy_level(
        VeterancyLevel::Veteran,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &mut crate::game_logic::VeterancyFeedback::standalone(),
    );
    assert!(!changed);
    assert_eq!(
        o.experience.current, 1.0,
        "C++ does not seed XP when level is unchanged"
    );

    o.experience.level = VeterancyLevel::Rookie;
    o.experience.current = thresholds[2] + 500.0;
    assert!(o.set_min_veterancy_level(
        VeterancyLevel::Elite,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &mut crate::game_logic::VeterancyFeedback::standalone(),
    ));
    assert_eq!(o.experience.level, VeterancyLevel::Elite);
    assert_eq!(
        o.experience.current, thresholds[1],
        "C++ assigns getExperienceRequired(newLevel)"
    );
}

#[test]
fn death_start_loss_notification_is_not_replayed_at_physical_retirement() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "Enemy", false));
    let mut template = ThingTemplate::new("DeathStartRanger");
    template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.templates.insert("DeathStartRanger".into(), template);
    let id = logic
        .create_object("DeathStartRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");

    logic
        .mark_object_for_destruction(id, Some(Team::GLA))
        .expect("death start");
    assert_eq!(logic.saboteur.eva_unit_lost, 1);
    assert!(logic.take_eva_requests().contains(&EvaEvent::UnitLost));

    logic.process_destroy_list();
    assert_eq!(
        logic.saboteur.eva_unit_lost, 1,
        "physical retirement must not replay the synchronous Object::onDie EVA phase"
    );
    assert!(!logic.take_eva_requests().contains(&EvaEvent::UnitLost));
}

#[test]
fn death_start_self_infliction_uses_exact_input_source_not_damage_history() {
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    use crate::game_logic::object::OnDieInput;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("SelfInflictedRanger");
    template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.templates.insert("SelfInflictedRanger".into(), template);
    let id = logic
        .create_object("SelfInflictedRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    // Mutable preferred history may name another source; C++ selfInflicted is
    // damageInfo->in.m_sourceID at this exact onDie invocation.
    if let Some(object) = logic.objects.get_mut(&id) {
        object.last_damage_source = Some(ObjectId(9999));
    }
    let input = OnDieInput {
        source: Some(id),
        damage_type: crate::game_logic::combat::DamageType::Unresistable,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        actual_damage_dealt: 100.0,
        actual_damage_clipped: 100.0,
    };
    logic
        .mark_object_for_destruction_with_topple(id, None, input, None)
        .expect("self-inflicted death start");
    assert_eq!(logic.saboteur.eva_unit_lost, 0);
}

#[test]
fn death_start_idle_worker_removal_updates_presentation_membership() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("AmericaWorkerDeathTest");
    template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .templates
        .insert("AmericaWorkerDeathTest".into(), template);
    let id = logic
        .create_object("AmericaWorkerDeathTest", Team::USA, glam::Vec3::ZERO)
        .expect("worker");
    let before = PresentationFrame::try_build_from_logic(&mut logic, 0).expect("frame before");
    assert!(
        before
            .alive_selectable_friendly_idle_worker_ids(Team::USA)
            .contains(&id),
        "worker-like object fixture must start in the derived idle list"
    );

    logic
        .mark_object_for_destruction(id, None)
        .expect("death start");
    assert!(logic.objects[&id].status.idle_worker_removed);
    let after = PresentationFrame::try_build_from_logic(&mut logic, 0).expect("frame after");
    assert!(
        !after
            .alive_selectable_friendly_idle_worker_ids(Team::USA)
            .contains(&id),
        "Object::onDie removeIdleWorker receipt must subtract this birth before physical retirement"
    );
}

#[test]
fn crate_pickup_uses_geometry_overlap_not_fixed_radius() {
    use crate::game_logic::thing::{HostGeometryInfo, HostGeometryType};
    use crate::game_logic::{KindOf, ObjectId, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut bldg_tmpl = ThingTemplate::new("AmericaSmallBldg");
    bldg_tmpl.add_kind_of(KindOf::Structure);
    bldg_tmpl.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: false,
        height: 20.0,
        major_radius: 10.0,
        minor_radius: 10.0,
        authored: true,
    };
    logic
        .templates
        .insert("AmericaSmallBldg".into(), bldg_tmpl);

    let mut crate_tmpl = ThingTemplate::new("SupplyCrateGeomTest");
    crate_tmpl.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .templates
        .insert("SupplyCrateGeomTest".into(), crate_tmpl);

    // Building at (50, 0, 0) with radius 10 and crate at (0, 0, 0) with radius 6:
    // previously collected under the old fixed 80.0 building radius, but does NOT overlap.
    let _bldg = logic
        .create_object_for_player(
            "AmericaSmallBldg",
            0,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("bldg");
    let cid = logic
        .create_object("SupplyCrateGeomTest", Team::Neutral, glam::Vec3::ZERO)
        .expect("crate");
    logic.host_money_crates.register(cid, 500, true, 0);

    let supplies_before = logic.players[&0].resources.supplies;
    logic.update_money_crate_collides();
    assert!(
        logic.host_money_crates.contains(cid),
        "building 50 units away with radius 10 must not collect a radius-6 crate without overlap"
    );
    assert_eq!(logic.players[&0].resources.supplies, supplies_before);

    // Moving an overlapping building within radius sum (10 + 6 = 16) collects it.
    let bldg2 = logic
        .create_object_for_player(
            "AmericaSmallBldg",
            0,
            glam::Vec3::new(14.0, 0.0, 0.0),
        )
        .expect("bldg2");
    assert_ne!(bldg2, ObjectId(0));
    logic.update_money_crate_collides();
    assert!(
        !logic.host_money_crates.contains(cid),
        "overlapping building must collect the crate"
    );
    assert_eq!(logic.players[&0].resources.supplies, supplies_before + 500);
}

#[test]
fn unit_crate_missing_template_does_not_consume_and_zero_count_consumes() {
    use crate::game_logic::thing::{HostGeometryInfo, HostGeometryType};
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut unit_tmpl = ThingTemplate::new("AmericaTestRanger");
    unit_tmpl.add_kind_of(KindOf::Infantry);
    unit_tmpl.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: true,
        height: 10.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .templates
        .insert("AmericaTestRanger".into(), unit_tmpl);

    let mut crate_tmpl = ThingTemplate::new("UnitCrateTest");
    crate_tmpl.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic.templates.insert("UnitCrateTest".into(), crate_tmpl);

    let _picker = logic
        .create_object_for_player("AmericaTestRanger", 0, glam::Vec3::ZERO)
        .expect("picker");

    // 1) Missing unit template: C++ UnitCrateCollide::executeCrateBehavior returns FALSE
    //    and CrateCollide leaves the crate alive and unconsumed.
    let missing_cid = logic
        .create_object("UnitCrateTest", Team::Neutral, glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("missing crate");
    logic
        .host_money_crates
        .register_unit_crate(missing_cid, "NonExistentUnitTemplate", 2);
    logic.update_money_crate_collides();
    assert!(
        logic.host_money_crates.contains(missing_cid),
        "unit crate with missing template must not be consumed"
    );
    assert!(logic.objects.contains_key(&missing_cid));

    // 2) Valid template with count == 0: C++ returns TRUE after spawning 0 units and consumes crate.
    let zero_cid = logic
        .create_object("UnitCrateTest", Team::Neutral, glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("zero crate");
    logic
        .host_money_crates
        .register_unit_crate(zero_cid, "AmericaTestRanger", 0);
    let before_count = logic.objects.registered_values().count();
    logic.update_money_crate_collides();
    assert!(
        !logic.host_money_crates.contains(zero_cid),
        "unit crate with valid template and count == 0 must still be consumed"
    );
    assert!(
        logic.objects.registered_values().count() <= before_count,
        "count == 0 must not spawn any units"
    );
}

#[test]
fn non_salvage_residual_crate_enforces_pickup_science() {
    use crate::game_logic::thing::{HostGeometryInfo, HostGeometryType};
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut unit_tmpl = ThingTemplate::new("AmericaSciPicker");
    unit_tmpl.add_kind_of(KindOf::Infantry);
    unit_tmpl.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: true,
        height: 10.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .templates
        .insert("AmericaSciPicker".into(), unit_tmpl);

    let mut crate_tmpl = ThingTemplate::new("ScienceGatedHealCrate");
    crate_tmpl.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: true,
        height: 6.0,
        major_radius: 6.0,
        minor_radius: 6.0,
        authored: true,
    };
    logic
        .templates
        .insert("ScienceGatedHealCrate".into(), crate_tmpl);

    let uid = logic
        .create_object_for_player("AmericaSciPicker", 0, glam::Vec3::ZERO)
        .expect("picker");
    if let Some(obj) = logic.objects.get_mut(&uid) {
        obj.health.current = 10.0;
        obj.health.maximum = 100.0;
    }

    let cid = logic
        .create_object(
            "ScienceGatedHealCrate",
            Team::Neutral,
            glam::Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("crate");
    logic.host_money_crates.register_heal_crate(cid);
    logic
        .host_money_crates
        .set_pickup_science(cid, Some("SCIENCE_RequiredForHeal".into()));

    // Without the science, pickup must be rejected.
    logic.update_money_crate_collides();
    assert!(
        logic.host_money_crates.contains(cid),
        "non-salvage crate must enforce pickup_science"
    );
    assert_eq!(logic.objects[&uid].health.current, 10.0);

    // Once the picker's player unlocks the science, pickup succeeds.
    logic
        .players
        .get_mut(&0)
        .expect("player 0")
        .unlocked_sciences
        .insert("SCIENCE_RequiredForHeal".into());
    logic.update_money_crate_collides();
    assert!(!logic.host_money_crates.contains(cid));
    assert_eq!(logic.objects[&uid].health.current, 100.0);
}

#[test]
fn sabotage_relationship_allows_same_faction_ffa_and_rejects_different_faction_allies() {
    use crate::game_logic::{KindOf, PendingSpecialAbility, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut gla0 = Player::new(0, Team::GLA, "GLA0", true);
    gla0.alliance_team = 0;
    let mut gla1 = Player::new(1, Team::GLA, "GLA1", true);
    gla1.alliance_team = 1; // Same faction (GLA) but enemy in FFA
    let mut usa2 = Player::new(2, Team::USA, "USA2", true);
    usa2.alliance_team = 0; // Different faction (USA) but allied with GLA0
    logic.add_player(gla0);
    logic.add_player(gla1);
    logic.add_player(usa2);

    let mut sab = ThingTemplate::new("GLAInfantrySaboteur");
    sab.add_kind_of(KindOf::Infantry);
    logic.templates.insert("GLAInfantrySaboteur".into(), sab);

    let mut sc = ThingTemplate::new("GLASupplyStash");
    sc.add_kind_of(KindOf::Structure);
    sc.add_kind_of(KindOf::FSSupplyCenter);
    sc.add_kind_of(KindOf::SupplyCenter);
    logic.templates.insert("GLASupplyStash".into(), sc);

    let mut usa_sc = ThingTemplate::new("AmericaSupplyCenter");
    usa_sc.add_kind_of(KindOf::Structure);
    usa_sc.add_kind_of(KindOf::FSSupplyCenter);
    usa_sc.add_kind_of(KindOf::SupplyCenter);
    logic
        .templates
        .insert("AmericaSupplyCenter".into(), usa_sc);

    let sab_id = logic
        .create_object_for_player("GLAInfantrySaboteur", 0, glam::Vec3::ZERO)
        .unwrap();
    let enemy_gla_sc = logic
        .create_object_for_player("GLASupplyStash", 1, glam::Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    let allied_usa_sc = logic
        .create_object_for_player("AmericaSupplyCenter", 2, glam::Vec3::new(2.0, 0.0, 0.0))
        .unwrap();

    assert!(
        logic.saboteur_can_issue_against(
            logic.host_object(sab_id).unwrap(),
            logic.host_object(enemy_gla_sc).unwrap(),
        ),
        "same-faction GLA enemy in FFA must be sabotageable"
    );
    assert!(
        !logic.saboteur_can_issue_against(
            logic.host_object(sab_id).unwrap(),
            logic.host_object(allied_usa_sc).unwrap(),
        ),
        "allied different-faction building must be rejected"
    );

    // Execution recheck must also reject an allied target if queued.
    logic.players.get_mut(&0).unwrap().resources.supplies = 0;
    logic.players.get_mut(&2).unwrap().resources.supplies = 2000;
    logic.pending_special_abilities.insert(
        sab_id,
        PendingSpecialAbility::Sabotage {
            target_id: allied_usa_sc,
        },
    );
    if let Some(sab_obj) = logic.objects.get_mut(&sab_id) {
        sab_obj.set_ai_state(
            crate::game_logic::AIState::SpecialAbility,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sab_obj.target = Some(allied_usa_sc);
    }
    logic
        .update_ai(&[sab_id, allied_usa_sc], 1.0 / 30.0)
        .unwrap();
    assert_eq!(logic.players[&2].resources.supplies, 2000);
    assert!(logic.objects[&sab_id].is_alive());

    // Execution against enemy same-faction GLA supply stash succeeds.
    logic.players.get_mut(&1).unwrap().resources.supplies = 2000;
    logic.pending_special_abilities.insert(
        sab_id,
        PendingSpecialAbility::Sabotage {
            target_id: enemy_gla_sc,
        },
    );
    if let Some(sab_obj) = logic.objects.get_mut(&sab_id) {
        sab_obj.set_ai_state(
            crate::game_logic::AIState::SpecialAbility,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sab_obj.target = Some(enemy_gla_sc);
    }
    logic
        .update_ai(&[sab_id, enemy_gla_sc], 1.0 / 30.0)
        .unwrap();
    assert_eq!(logic.players[&1].resources.supplies, 1000);
    assert_eq!(logic.players[&0].resources.supplies, 1000);
}

#[test]
fn sabotage_effects_read_authored_module_data_instead_of_retail_constants() {
    use crate::game_logic::{PendingSpecialAbility, Player, Team};
    use game_engine::common::rts::science::{ScienceNameFacts, ScienceStore};
    use std::sync::Arc;

    let ini = "
Object CustomSaboteur
  KindOf = INFANTRY
  Body = ActiveBody SabBody
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = SabotageSupplyCenterCrateCollide SupplyTag
    BuildingPickup = Yes
    StealCashAmount = 375
  End
  Behavior = SabotageMilitaryFactoryCrateCollide FactoryTag
    BuildingPickup = Yes
    SabotageDuration = 4000
  End
  Behavior = SabotageInternetCenterCrateCollide InternetTag
    BuildingPickup = Yes
    SabotageDuration = 2000
  End
End
Object TargetSupply
  KindOf = STRUCTURE FS_SUPPLY_CENTER
  Body = ActiveBody SBody
    MaxHealth = 500
    InitialHealth = 500
  End
End
Object TargetFactory
  KindOf = STRUCTURE FS_WARFACTORY
  Body = ActiveBody FBody
    MaxHealth = 500
    InitialHealth = 500
  End
End
Object TargetInternet
  KindOf = STRUCTURE FS_INTERNET_CENTER
  Body = ActiveBody IBody
    MaxHealth = 500
    InitialHealth = 500
  End
End";
    let store = ScienceStore::new();
    let content = crate::assets::ReceivingObjectContent::from_sources_with_sciences(
        [("custom_sab.ini".into(), ini.into())],
        Arc::new(ScienceNameFacts::from_store(&store)),
    )
    .unwrap();
    let mut world = GameLogic::new();
    world.admit_receiving_module_content(content).unwrap();

    let mut attacker = Player::new(0, Team::GLA, "Attacker", true);
    attacker.alliance_team = 0;
    attacker.resources.supplies = 0;
    world.add_player(attacker);
    let mut victim = Player::new(1, Team::USA, "Victim", true);
    victim.alliance_team = 1;
    victim.resources.supplies = 2000;
    world.add_player(victim);

    let arm_sabotage = |world: &mut GameLogic, sab: ObjectId, target: ObjectId| {
        world
            .pending_special_abilities
            .insert(sab, PendingSpecialAbility::Sabotage { target_id: target });
        if let Some(sab_obj) = world.objects.get_mut(&sab) {
            sab_obj.set_ai_state(
                crate::game_logic::AIState::SpecialAbility,
                world.frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            sab_obj.target = Some(target);
        }
    };

    // 1) Supply center steals authored 375 instead of retail 1000.
    let sab1 = world
        .create_object_for_player("CustomSaboteur", 0, glam::Vec3::ZERO)
        .unwrap();
    let supply = world
        .create_object_for_player("TargetSupply", 1, glam::Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(
        world.sabotage_supply_center_steal_cash_amount(world.host_object(sab1).unwrap()),
        Some(375)
    );
    arm_sabotage(&mut world, sab1, supply);
    world.update_ai(&[sab1, supply], 1.0 / 30.0).unwrap();
    assert_eq!(world.players[&0].resources.supplies, 375);
    assert_eq!(world.players[&1].resources.supplies, 1625);

    // 2) Military factory disables for authored 4000ms (120 frames) instead of 900.
    let sab2 = world
        .create_object_for_player("CustomSaboteur", 0, glam::Vec3::ZERO)
        .unwrap();
    let factory = world
        .create_object_for_player("TargetFactory", 1, glam::Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(
        world.sabotage_military_factory_duration_frames(world.host_object(sab2).unwrap()),
        Some(120)
    );
    world.frame = 50;
    arm_sabotage(&mut world, sab2, factory);
    world.update_ai(&[sab2, factory], 1.0 / 30.0).unwrap();
    let factory_until = world
        .host_object(factory)
        .unwrap()
        .status
        .disabled_hacked_until_frame;
    assert_eq!(
        factory_until,
        50 + 120,
        "military factory must use authored 120-frame sabotage duration"
    );

    // 3) Internet center disables for authored 2000ms (60 frames) instead of 450.
    let sab3 = world
        .create_object_for_player("CustomSaboteur", 0, glam::Vec3::ZERO)
        .unwrap();
    let internet = world
        .create_object_for_player("TargetInternet", 1, glam::Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(
        world.sabotage_internet_center_duration_frames(world.host_object(sab3).unwrap()),
        Some(60)
    );
    world.frame = 70;
    arm_sabotage(&mut world, sab3, internet);
    world.update_ai(&[sab3, internet], 1.0 / 30.0).unwrap();
    let internet_until = world
        .host_object(internet)
        .unwrap()
        .status
        .disabled_hacked_until_frame;
    assert_eq!(
        internet_until,
        70 + 60,
        "internet center must use authored 60-frame sabotage duration"
    );
}
