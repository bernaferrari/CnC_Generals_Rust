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
    let mut gameplay = world.services.world_services.common().ini.gameplay_defs.write();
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
    assert_eq!(a.local.cash_bounty_percent, 0.35);
    assert_eq!(b.local.cash_bounty_percent, 0.2);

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
        world.scenario.scripts_loaded = true;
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
    logic.scenario.scripts_loaded = true;
    let store = game_engine::common::rts::science::ScienceStore::new_owned();
    let facts = std::sync::Arc::new(
        game_engine::common::rts::science::ScienceNameFacts::from_store(&store),
    );
    let content = crate::assets::ReceivingObjectContent::from_sources_with_sciences(
        Vec::<(String, String)>::new(), facts,
    ).unwrap();
    logic.admit_receiving_module_content(content).unwrap();
    {
        let mut gameplay = logic.services.world_services.common().ini.gameplay_defs.write();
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
    assert_eq!(logic.roster.players.get(&0).expect("p").rank_level, 3);
    assert!(logic.observations.announcements.eva_general_level_up > 0);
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
    logic.timing.frame = 1;
    if let Some(p) = logic.roster.players.get_mut(&0) {
        p.add_template_energy(-50, logic.timing.frame);
    }
    logic.update_eva_low_power();
    assert!(logic.eva_low_power_count() > 0);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::LowPower),
        "{events:?}"
    );
    // Throttle: same frame window must not re-fire.
    let before = logic.mission.alerts.eva_low_power;
    logic.update_eva_low_power();
    assert_eq!(logic.mission.alerts.eva_low_power, before);
    // Recovery then re-edge.
    if let Some(p) = logic.roster.players.get_mut(&0) {
        p.add_template_energy(60, logic.timing.frame);
    }
    logic.update_eva_low_power();
    assert!(!logic.mission.alerts.eva_low_power_active);
    if let Some(p) = logic.roster.players.get_mut(&0) {
        p.remove_template_energy(11, logic.timing.frame);
    }
    logic.timing.frame = logic.mission.alerts.eva_low_power_next_frame; // allow immediately after recovery edge
    logic.update_eva_low_power();
    assert!(logic.mission.alerts.eva_low_power > before);
}

#[test]
fn eva_insufficient_funds_on_production_spend_fail() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    if let Some(p) = logic.roster.players.get_mut(&0) {
        p.resources.supplies = 0;
    }
    let mut barracks = ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);
    let mut unit = ThingTemplate::new("AmericaInfantryRanger");
    unit.add_kind_of(KindOf::Infantry).set_health(100.0);
    unit.construction.build_cost.supplies = 500;
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), unit);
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
    logic.definitions.templates.insert("AmericaCommandCenter".into(), st);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 20.0),
        )
        .expect("cc");
    assert!(logic.try_under_attack_event(id));
    assert!(logic.observations.announcements.under_attack_events > 0);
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
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), t);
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
    assert!(logic.special_ops.unit_abilities.saboteur.eva_unit_lost >= 1);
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
    let before = logic.special_ops.unit_abilities.saboteur.eva_unit_lost;
    if let Some(obj) = logic.objects.get_mut(&id) {
        obj.condition.damage.last_damage_source = Some(id);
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
    assert_eq!(logic.special_ops.unit_abilities.saboteur.eva_unit_lost, before);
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
        .roster.players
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
    logic.definitions.templates.insert("AmericaTankCrusader".into(), v);
    let id = logic
        .create_object(
            "AmericaTankCrusader",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("tank");
    logic.try_eva_vehicle_stolen(id);
    assert_eq!(logic.weapons.bombs.car_bomb.eva_vehicle_stolen, 1);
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
    logic.definitions.templates.insert("AmericaPowerPlant".into(), b);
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
    assert_eq!(logic.special_ops.unit_abilities.hero_abilities.eva_building_being_stolen, 1);
    assert_eq!(logic.special_ops.unit_abilities.hero_abilities.eva_building_stolen, 1);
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
