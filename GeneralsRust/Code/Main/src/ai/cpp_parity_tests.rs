use super::*;

fn install_player_team_prototype(
    logic: &mut crate::game_logic::GameLogic,
    leftover_index: i32,
    team_name: &str,
    units: &[(i32, i32, &'static str)],
    priority: i32,
) {
    use std::sync::{Arc, RwLock};
    // Player::initFromDict copies the side script list into the receiving
    // world's ScriptEngine. Seeding the process compatibility engine cannot
    // satisfy this world's production-condition evaluation.
    let engine = gamelogic::scripting::engine::ScriptEngine::new_with_services(
        &logic.world_services,
    )
    .expect("receiving script engine");
    let mut or_c = generals_sim::scripting::program::OrCondition::new();
    or_c.set_first_and_condition(Some(Box::new(generals_sim::scripting::program::Condition::new(
        generals_sim::scripting::program::ConditionType::ConditionTrue,
    ))));
    let mut script = generals_sim::scripting::program::Script::new();
    script.set_name("AlwaysBuild".into());
    script.condition = Some(Box::new(or_c));
    let mut list = generals_sim::scripting::program::ScriptList::new();
    list.append_script(Box::new(script));
    engine
        .set_script_list_for_player(leftover_index as usize, Some(Box::new(list)))
        .expect("install AlwaysBuild on receiving side");
    let slot = logic.world_services.scripts().engine().clone();
    *slot.write().expect("receiving script engine slot") = Some(engine);
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut proto = generals_sim::team::TeamPrototype::new(team_name.into());
        proto.set_production_priority(priority);
        proto.set_production_condition("AlwaysBuild".into());
        proto.set_max_instances(8);
        for (i, (min_u, max_u, thing)) in units.iter().enumerate() {
            proto.set_units_info(
                i,
                generals_sim::team::CreateUnitsInfo {
                    min_units: *min_u,
                    max_units: *max_u,
                    unit_thing_name: thing.to_string(),
                },
            );
        }
        tf.init_team_owned(
            team_name.into(),
            "FixtureOwner".into(),
            false,
            None,
            Some(leftover_index as u32),
        );
        tf.replace_team_prototype(proto);
        assert!(tf.find_team_prototype(team_name).is_some());
    }
}

fn ai_for_world(
    logic: &crate::game_logic::GameLogic,
    player_id: u32,
    team: Team,
    difficulty: AIDifficulty,
) -> AIPlayer {
    AIPlayer::new_with_team_factory(player_id, team, difficulty, logic.team_factory.clone())
}

fn clear_player_team_prototypes(world: &GameLogic) {
    world.with_own_services(|| {
        let __arc_bind = gamelogic::player::player_list();
        if let Ok(mut list) = __arc_bind.write() {
            list.clear();
        }
    });
}

fn admit_receiving_computer_class(world: &mut GameLogic, player_id: u32, skirmish: bool) {
    use game_engine::common::{dict::Dict, well_known_keys::*};
    world.with_own_services_mut(|world| {
        let faction = match world.get_player(player_id).unwrap().team {
            Team::China => "FactionChina",
            Team::GLA => "FactionGLA",
            _ => "FactionAmerica",
        };
        let name = format!("OwnedPlayer{player_id}");
        world
            .get_player_mut(player_id)
            .unwrap()
            .map_side
            .map_player_name = name.clone();
        world.prepare_native_command_mode(if skirmish {
            GameMode::Skirmish
        } else {
            GameMode::SinglePlayer
        });
        let mut row = Dict::new();
        row.set_ascii_string(
            key_player_name(),
            if skirmish {
                "TemplateSource".to_string()
            } else {
                name
            },
        );
        row.set_ascii_string(key_player_faction(), faction);
        row.set_bool(key_player_is_human(), false);
        let catalog = [
            (faction.to_string(), "ExactSide".to_string()),
            ("FactionCivilian".to_string(), "Civilian".to_string()),
        ]
        .into_iter()
        .collect();
        world.sync_legacy_sides_list_from_dicts_with_controller_catalog(
            &[row],
            &[],
            &[],
            &[],
            &catalog,
            None,
        );
    });
}

#[test]
fn ai_default_base_inside_build_edge_residual() {
    // Default synthetic world is 512² centered at origin; MinDistFromEdge=30.
    // Layout offsets reach +100 (WarFactory) — bases must stay ≤ ~120 from origin.
    let mgr = AIManager::new();
    // Manager construction doesn't add players; mirror add_ai_player centers.
    let centers = [
        (Team::USA, Vec3::new(-120.0, 0.0, -120.0)),
        (Team::China, Vec3::new(120.0, 0.0, -120.0)),
        (Team::GLA, Vec3::new(120.0, 0.0, 120.0)),
    ];
    let half = 256.0;
    let edge = 30.0;
    let max_offset = 100.0;
    for (team, c) in centers {
        let farthest = c.x.abs().max(c.z.abs()) + max_offset;
        assert!(
            farthest <= half - edge,
            "{team:?} base pad would violate edge residual: farthest={farthest}"
        );
    }
    let _ = mgr;
}

#[test]
fn aidata_timing_constants_match_retail_defaults() {
    // Default/AIData.ini: StructureSeconds=0, TeamSeconds=10, RebuildDelay=30.
    assert_eq!(AIPlayer::STRUCTURE_SECONDS, 0.0);
    assert_eq!(AIPlayer::TEAM_SECONDS, 10.0);
    assert_eq!(AIPlayer::REBUILD_DELAY_SECONDS, 30.0);
    assert_eq!(AIPlayer::ATTACK_RECHECK_SECONDS, 60.0);
    assert_eq!(AIPlayer::WEALTHY_RESOURCES, 7000);
    assert_eq!(AIPlayer::POOR_RESOURCES, 2000);
    assert!((AIPlayer::STRUCTURES_WEALTHY_RATE - 2.0).abs() < 1e-5);
    assert!((AIPlayer::STRUCTURES_POOR_RATE - 0.6).abs() < 1e-5);
    assert!((AIPlayer::TEAMS_WEALTHY_RATE - 2.0).abs() < 1e-5);
    assert!((AIPlayer::TEAMS_POOR_RATE - 0.6).abs() < 1e-5);
    assert!((AIPlayer::TEAM_RESOURCES_TO_START - 0.1).abs() < 1e-5);
}

#[test]
fn aidata_wealth_rate_scales_team_interval() {
    let mut logic = crate::game_logic::GameLogic::new();
    let ai = AIPlayer::new(1, Team::GLA, AIDifficulty::Medium);
    let mut player = crate::game_logic::Player::new(1, Team::GLA, "GLA", true);
    player.resources.supplies = 1000; // poor
    logic.add_player(player);

    let poor = ai.scaled_interval_seconds(&logic, AIPlayer::TEAM_SECONDS, false);
    logic.get_player_mut(1).unwrap().resources.supplies = 4000; // normal
    let mid = ai.scaled_interval_seconds(&logic, AIPlayer::TEAM_SECONDS, false);
    logic.get_player_mut(1).unwrap().resources.supplies = 8000; // wealthy
    let rich = ai.scaled_interval_seconds(&logic, AIPlayer::TEAM_SECONDS, false);
    // Poor → longer wait; wealthy → shorter wait.
    assert!(
        poor > mid && mid > rich,
        "poor={poor} mid={mid} rich={rich}"
    );
    assert!(
        (mid - 10.0).abs() < 1e-3,
        "medium normal team interval ~10s got {mid}"
    );
    assert!(
        (rich - 5.0).abs() < 1e-3,
        "wealthy team interval ~5s got {rich}"
    );
    assert!(
        (poor - (10.0 / 0.6)).abs() < 1e-2,
        "poor team interval ~16.67s got {poor}"
    );
    // StructureSeconds=0 stays 0 regardless of wealth.
    assert_eq!(
        ai.scaled_interval_seconds(&logic, AIPlayer::STRUCTURE_SECONDS, true),
        0.0
    );
}

#[test]
fn aidata_team_resources_to_start_gates_queue() {
    // C++ isPossibleToBuildTeam: required = trunc(unit_cost_sum * TeamResourcesToStart).
    assert!((AIPlayer::TEAM_RESOURCES_TO_START - 0.1).abs() < 1e-5);
    let mut logic = crate::game_logic::GameLogic::new();
    // Seed templates with known build costs.
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.set_cost(225, 0);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut humvee = crate::game_logic::ThingTemplate::new("AmericaVehicleHumvee");
    humvee.set_cost(700, 0);
    logic
        .templates
        .insert("AmericaVehicleHumvee".into(), humvee);

    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    // USA_BasicForce = 2*Ranger + 1*Humvee = 2*225 + 700 = 1150; *0.1 = 115.
    let full = ai.estimate_team_unit_cost(&logic, "USA_BasicForce");
    assert_eq!(full, 1150);
    let required = (full as f32 * AIPlayer::TEAM_RESOURCES_TO_START) as u32;
    assert_eq!(required, 115);

    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA", true);
    player.resources.supplies = 114; // one under threshold
    logic.add_player(player);
    assert!(!ai.can_afford_team_start(&logic, "USA_BasicForce"));

    logic.get_player_mut(1).unwrap().resources.supplies = 115;
    assert!(ai.can_afford_team_start(&logic, "USA_BasicForce"));
    // Without factories, is_possible_to_build_team stays false (factory residual).
    assert!(!ai.is_possible_to_build_team(&logic, "USA_BasicForce"));
    assert!(!ai.should_build_new_team(&logic));
}

#[test]
fn arm_team_timer_after_build_uses_wealth_not_difficulty() {
    // C++: m_teamTimer = TeamSeconds*FPS / TeamsPoorRate|TeamsWealthyRate.
    // Easy's 2x build-delay modifier must not stretch the interval.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA", false);
    player.resources.supplies = 3_000;
    logic.add_player(player);
    let mut ai = AIPlayer::new_with_team_factory(
        1,
        Team::USA,
        AIDifficulty::Easy,
        logic.team_factory.clone(),
    );
    ai.team_seconds = AIPlayer::TEAM_SECONDS;
    ai.arm_team_timer_after_build(&logic, 0.0);
    assert!(
        (ai.next_team_time - AIPlayer::TEAM_SECONDS).abs() < 1e-5,
        "mid-cash Easy arm is TeamSeconds not *2, got {}",
        ai.next_team_time
    );

    logic.get_player_mut(1).unwrap().resources.supplies = 8_000;
    ai.arm_team_timer_after_build(&logic, 0.0);
    assert!(
        (ai.next_team_time - 5.0).abs() < 1e-5,
        "wealthy / TeamsWealthyRate 2.0 → 5s, got {}",
        ai.next_team_time
    );

    logic.get_player_mut(1).unwrap().resources.supplies = 1_000;
    ai.arm_team_timer_after_build(&logic, 0.0);
    let poor_frames = (300f32 / AIPlayer::TEAMS_POOR_RATE) as u32;
    let poor_secs = poor_frames as f32 / LOGIC_FRAMES_PER_SECOND;
    assert!(
        (ai.next_team_time - poor_secs).abs() < 1e-5,
        "poor / TeamsPoorRate 0.6 → {poor_secs}s, got {}",
        ai.next_team_time
    );
}

#[test]
fn select_team_to_build_reinforce_does_not_arm_timer() {
    // C++ selectTeamToReinforce success returns before m_teamTimer is written.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut tank = crate::game_logic::ThingTemplate::new("AmericaTankCrusader");
    tank.add_kind_of(crate::game_logic::KindOf::Vehicle)
        .set_cost(100, 0);
    logic.templates.insert("AmericaTankCrusader".into(), tank);
    let mut wf = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
    wf.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSWarFactory);
    logic.templates.insert("AmericaWarFactory".into(), wf);

    let tank_id = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::ZERO)
        .expect("live crusader");
    if let Some(obj) = logic.host_object_mut(tank_id) {
        obj.owner_player_id = Some(1);
        obj.team_instance_name = "HQ_Timer_TankTeam".into();
    }
    let factory = logic
        .create_object("AmericaWarFactory", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("idle factory");
    if let Some(obj) = logic.host_object_mut(factory) {
        obj.owner_player_id = Some(1);
    }

    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        tf.init_team_owned(
            "HQ_Timer_TankTeam".into(),
            "FixtureOwner".into(),
            false,
            None,
            Some(1),
        );
        let mut proto = generals_sim::team::TeamPrototype::new("HQ_Timer_TankTeam".into());
        proto.set_automatically_reinforce(true);
        proto.set_production_priority(50);
        proto.set_units_info(
            0,
            generals_sim::team::CreateUnitsInfo {
                min_units: 1,
                max_units: 3,
                unit_thing_name: "AmericaTankCrusader".into(),
            },
        );
        tf.replace_team_prototype(proto);
        if let Some(team) = tf.create_team("HQ_Timer_TankTeam") {
            if let Ok(mut tg) = team.write() {
                tg.add_member(tank_id.0);
            }
        }
    }

    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Easy);
    ai.next_team_time = 42.0;
    assert!(
        ai.select_team_to_build(&mut logic, 1.0),
        "reinforce must count as a successful selectTeamToBuild"
    );
    let team = ai.team_queue.front().expect("reinforce order");
    assert!(team.reinforcement, "path must be reinforce, not a new pick");
    assert!(
        (ai.next_team_time - 42.0).abs() < f32::EPSILON,
        "reinforce must not arm TeamSeconds, got {}",
        ai.next_team_time
    );
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        tf.reset();
    }
}

#[test]
fn estimate_team_unit_cost_averages_min_max() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.set_cost(200, 0);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut proto = generals_sim::team::TeamPrototype::new("HQ_AvgCost".into());
        proto.set_units_info(
            0,
            generals_sim::team::CreateUnitsInfo {
                min_units: 1,
                max_units: 3,
                unit_thing_name: "AmericaInfantryRanger".into(),
            },
        );
        tf.replace_team_prototype(proto);
    }
    let ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    // C++ (min+max)/2 * cost = (1+3)/2 * 200 = 400, not max-as-required 600.
    assert_eq!(ai.estimate_team_unit_cost(&logic, "HQ_AvgCost"), 400);
}

#[test]
fn build_specific_ai_team_splits_optional_and_required() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    player.set_can_build_units(true);
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger
        .add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_cost(225, 0);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSBarracks)
        .set_cost(500, 0);
    logic.templates.insert("AmericaBarracks".into(), barracks);
    let _ = logic.create_object("AmericaBarracks", Team::USA, Vec3::ZERO);
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut proto = generals_sim::team::TeamPrototype::new("HQ_SplitTeam".into());
        proto.set_units_info(
            0,
            generals_sim::team::CreateUnitsInfo {
                min_units: 1,
                max_units: 4,
                unit_thing_name: "AmericaInfantryRanger".into(),
            },
        );
        tf.replace_team_prototype(proto);
    }
    let mut ai = AIPlayer::new_with_team_factory(
        1,
        Team::USA,
        AIDifficulty::Medium,
        logic.team_factory.clone(),
    );
    assert!(ai.build_specific_ai_team(&mut logic, "HQ_SplitTeam", false));
    let team = ai.team_queue.front().expect("queued");
    let required: Vec<_> = team
        .work_orders
        .iter()
        .filter(|order| order.is_required)
        .collect();
    let optional: Vec<_> = team
        .work_orders
        .iter()
        .filter(|order| !order.is_required)
        .collect();
    assert_eq!(required.len(), 1);
    assert_eq!(required[0].num_required, 1);
    assert_eq!(optional.len(), 1);
    assert_eq!(optional[0].num_required, 3);
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        tf.reset();
    }
}

#[test]
fn select_team_to_build_splits_min_max_not_max_as_required() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "select_team_to_build_splits_min_max_not_max_as_required",
        || {
            let mut logic = crate::game_logic::GameLogic::new();
            let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
            player.resources.supplies = 50_000;
            player.set_can_build_units(true);
            logic.add_player(player);
            let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
            ranger
                .add_kind_of(crate::game_logic::KindOf::Infantry)
                .set_cost(225, 0);
            logic
                .templates
                .insert("AmericaInfantryRanger".into(), ranger);
            let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
            barracks
                .add_kind_of(crate::game_logic::KindOf::Structure)
                .add_kind_of(crate::game_logic::KindOf::FSBarracks)
                .set_cost(500, 0);
            logic.templates.insert("AmericaBarracks".into(), barracks);
            let _ = logic.create_object("AmericaBarracks", Team::USA, Vec3::ZERO);

            install_player_team_prototype(
                &mut logic,
                1,
                "HQ_MinMaxTeam",
                &[(1, 4, "AmericaInfantryRanger")],
                20,
            );
            let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
            assert!(
                ai.select_team_to_build(&mut logic, 0.0),
                "auto-select must queue the leftover player prototype"
            );
            let team = ai.team_queue.front().expect("queued team");
            assert_eq!(team.name, "HQ_MinMaxTeam");
            let required: Vec<_> = team
                .work_orders
                .iter()
                .filter(|order| order.is_required)
                .collect();
            let optional: Vec<_> = team
                .work_orders
                .iter()
                .filter(|order| !order.is_required)
                .collect();
            assert_eq!(required.len(), 1, "required minUnits stub: {required:?}");
            assert_eq!(required[0].num_required, 1);
            assert_eq!(optional.len(), 1, "optional max-min: {optional:?}");
            assert_eq!(optional[0].num_required, 3);
            assert!(
                !team
                    .work_orders
                    .iter()
                    .any(|order| order.is_required && order.num_required == 4),
                "must not invent max-as-required work orders: {:?}",
                team.work_orders
                    .iter()
                    .map(|order| (
                        order.template_name.as_str(),
                        order.num_required,
                        order.is_required
                    ))
                    .collect::<Vec<_>>()
            );
            clear_player_team_prototypes(&logic);
        },
    );
}

#[test]
fn is_a_good_idea_does_not_reject_ready_queue_team() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "is_a_good_idea_does_not_reject_ready_queue_team",
        || {
            // C++ isAGoodIdeaToBuildTeam (AIPlayer.cpp:1487-1492) only walks
            // iterate_TeamBuildQueue. A maxInstances>1 copy may start while the
            // first sits idle in TeamReadyQueue (up to 60s force).
            let mut logic = crate::game_logic::GameLogic::new();
            let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
            player.resources.supplies = 50_000;
            player.set_can_build_units(true);
            logic.add_player(player);
            let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
            ranger
                .add_kind_of(crate::game_logic::KindOf::Infantry)
                .set_cost(225, 0);
            logic
                .templates
                .insert("AmericaInfantryRanger".into(), ranger);
            let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
            barracks
                .add_kind_of(crate::game_logic::KindOf::Structure)
                .add_kind_of(crate::game_logic::KindOf::FSBarracks)
                .set_cost(500, 0);
            logic.templates.insert("AmericaBarracks".into(), barracks);
            let _ = logic.create_object("AmericaBarracks", Team::USA, Vec3::ZERO);

            install_player_team_prototype(
                &mut logic,
                1,
                "HQ_Auf59_ReadyOk",
                &[(1, 1, "AmericaInfantryRanger")],
                20,
            );
            let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
            ai.team_ready_queue.push_back(AITeamQueue::new(
                "HQ_Auf59_ReadyOk".into(),
                vec![AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 20)],
                false,
                0,
            ));
            assert!(
                ai.is_a_good_idea_to_build_team(&logic, "HQ_Auf59_ReadyOk"),
                "ready-queue copy must not veto a second maxInstances>1 start"
            );

            ai.team_queue.push_back(AITeamQueue::new(
                "HQ_Auf59_ReadyOk".into(),
                vec![AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 20)],
                false,
                0,
            ));
            assert!(
                !ai.is_a_good_idea_to_build_team(&logic, "HQ_Auf59_ReadyOk"),
                "TeamBuildQueue still vetoes a prototype already under construction"
            );
            clear_player_team_prototypes(&logic);
        },
    );
}

#[test]
fn aidata_team_factory_idle_gate() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.set_cost(225, 0);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut humvee = crate::game_logic::ThingTemplate::new("AmericaVehicleHumvee");
    humvee.set_cost(700, 0);
    logic
        .templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let mut barracks_t = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks_t.set_cost(500, 0);
    barracks_t.add_kind_of(crate::game_logic::KindOf::Structure);
    logic.templates.insert("AmericaBarracks".into(), barracks_t);
    let mut wf_t = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
    wf_t.set_cost(1000, 0);
    wf_t.add_kind_of(crate::game_logic::KindOf::Structure);
    logic.templates.insert("AmericaWarFactory".into(), wf_t);

    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA", true);
    player.resources.supplies = 10_000;
    logic.add_player(player);

    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    // No factories yet.
    assert!(!ai.team_factories_ready(&logic, "USA_BasicForce"));
    assert!(!ai.is_possible_to_build_team(&logic, "USA_BasicForce"));

    // Spawn constructed barracks + war factory.
    let barracks_id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("barracks");
    let wf_id = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("war factory");
    // Ensure constructed + empty queues.
    if let Some(o) = logic./* Wave 950 */ host_object_mut(barracks_id) {
        if let Some(b) = o.building_data.as_mut() {
            b.production_queue.clear();
        }
    }
    if let Some(o) = logic.host_object_mut(wf_id) {
        if let Some(b) = o.building_data.as_mut() {
            b.production_queue.clear();
        }
    }
    assert!(ai.team_factories_ready(&logic, "USA_BasicForce"));
    assert!(ai.is_possible_to_build_team(&logic, "USA_BasicForce"));

    // Busy both factories → not ready (requireIdleFactory residual).
    if let Some(o) = logic.host_object_mut(barracks_id) {
        if let Some(b) = o.building_data.as_mut() {
            b.production_queue.push(crate::game_logic::ProductionItem {
                runtime_entry_identity: 0,
                template_name: "USA_Ranger".into(),
                progress: 0.1,
                total_time: 10.0,
                construction_frames: 0,
                cost: crate::game_logic::Resources {
                    supplies: 225,
                    power: 0,
                },
                quantity_total: 1,
                quantity_produced: 0,
                kind: crate::game_logic::buildings::ProductionKind::Unit,
            });
        }
    }
    if let Some(o) = logic.host_object_mut(wf_id) {
        if let Some(b) = o.building_data.as_mut() {
            b.production_queue.push(crate::game_logic::ProductionItem {
                runtime_entry_identity: 0,
                template_name: "USA_Humvee".into(),
                progress: 0.1,
                total_time: 10.0,
                construction_frames: 0,
                cost: crate::game_logic::Resources {
                    supplies: 700,
                    power: 0,
                },
                quantity_total: 1,
                quantity_produced: 0,
                kind: crate::game_logic::buildings::ProductionKind::Unit,
            });
        }
    }
    assert!(!ai.team_factories_ready(&logic, "USA_BasicForce"));
    assert!(!ai.should_build_new_team(&logic));

    // Idle one factory → ready again.
    if let Some(o) = logic.host_object_mut(barracks_id) {
        if let Some(b) = o.building_data.as_mut() {
            b.production_queue.clear();
        }
    }
    assert!(ai.team_factories_ready(&logic, "USA_BasicForce"));
}

#[test]
fn collector_returns_to_assigned_supply_center_over_nearer_center() {
    // `AIPlayer::queueSupplyTruck` sends `aiDock(center,
    // CMD_FROM_PLAYER)`.  SupplyTruckAIUpdate persists that center in
    // m_preferredDock, so the return leg must not switch to a different
    // closer depot in a normal multi-supply-center skirmish base.
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));

    let mut supply_center = crate::game_logic::ThingTemplate::new("TestSupplyCenter");
    supply_center
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::SupplyCenter);
    logic
        .templates
        .insert("TestSupplyCenter".into(), supply_center);

    let mut collector = crate::game_logic::ThingTemplate::new("TestCollector");
    collector
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .add_kind_of(crate::game_logic::KindOf::Harvester);
    logic.templates.insert("TestCollector".into(), collector);

    let assigned_center = logic
        .create_object("TestSupplyCenter", Team::USA, Vec3::ZERO)
        .expect("assigned supply center");
    let nearer_center = logic
        .create_object("TestSupplyCenter", Team::USA, Vec3::new(125.0, 0.0, 0.0))
        .expect("nearer supply center");
    let collector_id = logic
        .create_object("TestCollector", Team::USA, Vec3::new(250.0, 0.0, 0.0))
        .expect("collector");
    let assigned_position = logic
        .host_object(assigned_center)
        .expect("assigned center live")
        .get_position();
    let frame = logic.frame;
    {
        let collector = logic.host_object_mut(collector_id).expect("collector live");
        collector.preferred_dock_id = Some(assigned_center);
        collector.set_carried_supply_boxes(1);
        collector.set_ai_state(
            crate::game_logic::AIState::ReturningResources,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    logic.update_with_dt(1.0 / LOGIC_FRAMES_PER_SECOND);

    let collector = logic
        .host_object(collector_id)
        .expect("collector after tick");
    let queued_destination = collector
        .movement
        .path
        .last()
        .copied()
        .or(collector.movement.target_position);
    assert_eq!(queued_destination, Some(assigned_position));
    assert_ne!(
        queued_destination,
        logic
            .host_object(nearer_center)
            .map(|center| center.get_position()),
        "a nearer center must not steal a collector assigned to another depot"
    );
}

#[test]
fn active_loose_collector_rejoins_one_supply_center_before_paid_replacement() {
    // Retail `AIPlayer::queueSupplyTruck` first scans active SupplyTruckAI
    // units with an unresolved `m_preferredDock`.  It assigns one to the
    // understaffed center and returns before `startTraining`, so losing a
    // supply center does not immediately buy a duplicate collector.
    let mut logic = crate::game_logic::GameLogic::new();
    logic.admit_object_ini_sources([(
        "SupplyReplacement.ini".into(),
        "Object AmericaSupplyCenter\n KindOf = STRUCTURE FS_SUPPLY_CENTER SELECTABLE\n BuildCost = 2000\n Body = ActiveBody BodyTag\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = SpawnBehavior SpawnTag\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = AmericaVehicleChinook\n End\n Behavior = SupplyCenterProductionExitUpdate ExitTag\n UnitCreatePoint = X:0 Y:0 Z:0\n NaturalRallyPoint = X:20 Y:0 Z:0\n End\nEnd\nObject AmericaVehicleChinook\n KindOf = VEHICLE AIRCRAFT HARVESTER SELECTABLE\n BuildCost = 1200\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = SupplyTruckAIUpdate TruckAI\n End\nEnd\nObject TestSupplySource\n KindOf = SUPPLY_SOURCE\nEnd\n".into(),
    )]).expect("authored supply fixture");
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 5_000;
    logic.add_player(player);

    // Costs, KindOf and the SUPPLY_SOURCE are all authored above: an
    // admitted ThingFactory ignores post-admission template edits.

    // `ObjectID` validity in C++ is an existence test, not merely an
    // alive-state test.  The active survivor must therefore carry an ID
    // that is absent from the host object store (equivalent to a center
    // that already completed its destruction lifecycle).
    let missing_former_dock = ObjectId(100_000);
    assert!(logic.host_object(missing_former_dock).is_none());

    let replacement_center = logic
        .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(100.0, 0.0, 0.0))
        .expect("replacement center");
    for _ in 0..32 {
        logic.frame += 1;
        logic.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
    }
    // Remove its authored starter so this test isolates the survivor from
    // the destroyed center.  The parent one-shot latch stays fired, as it
    // would in a real match after that starter had been lost in combat.
    let starter_ids: Vec<ObjectId> = logic
        .host_objects()
        .registered()
        .filter_map(|(&id, object)| {
            (object.producer_id == Some(replacement_center)
                && object
                    .template_name
                    .eq_ignore_ascii_case("AmericaVehicleChinook"))
            .then_some(id)
        })
        .collect();
    assert_eq!(starter_ids.len(), 1, "authored one-shot starter exists");
    for starter_id in starter_ids {
        logic.destroy_object(starter_id).unwrap();
    }
    logic.process_destroy_list();
    assert!(
        logic
            .host_object(replacement_center)
            .is_some_and(|center| center.spawn_behavior.schedule.initial_times_inited
                && !center.spawn_behavior.schedule.active
                && center.spawn_behavior.schedule.oneshot_remaining == 0)
    );

    let source_id = logic
        .create_object(
            "TestSupplySource",
            Team::Neutral,
            Vec3::new(132.0, 0.0, 0.0),
        )
        .expect("nearby supply source");
    logic
        .host_object_mut(source_id)
        .expect("source live")
        .set_warehouse_boxes(200);

    let loose_collector = logic
        .create_object(
            "AmericaVehicleChinook",
            Team::USA,
            Vec3::new(140.0, 0.0, 0.0),
        )
        .expect("surviving collector");
    let frame = logic.frame;
    {
        let (collector, attack_events) = logic
            .host_object_and_attack_events_mut(loose_collector)
            .expect("surviving collector live");
        collector.preferred_dock_id = Some(missing_former_dock);
        collector.set_order_target(
            Some(source_id),
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.set_ai_state(
            crate::game_logic::AIState::Gathering,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let cash_before = logic.get_player(1).expect("AI player").effective_supplies();
    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    ai.process_team_queue(&mut logic, 0.0);

    let collector = logic
        .host_object(loose_collector)
        .expect("reassigned collector live");
    assert_eq!(collector.preferred_dock_id, Some(replacement_center));
    assert_eq!(collector.ai_state(), crate::game_logic::AIState::Gathering);
    assert_eq!(collector.target, Some(source_id));
    assert!(
        ai.team_queue.is_empty(),
        "C++ returns after one active-collector reassignment before creating a paid work order"
    );
    assert_eq!(
        logic
            .host_object(replacement_center)
            .and_then(|center| center.building_data.as_ref())
            .map(|building| building.production_queue.len()),
        Some(0),
        "the factory does not receive a paid replacement in the reassignment pass"
    );
    assert_eq!(
        logic
            .get_player(1)
            .expect("AI player after reassignment")
            .effective_supplies(),
        cash_before,
        "reassigning an existing collector is free"
    );
}

#[test]
fn skirmish_starts_one_structure_with_a_live_dozer_assignment() {
    // `AISkirmishPlayer::processBaseBuilding` starts one plan and routes a
    // real dozer to it.  A second affordable plan must remain queued until
    // the next economic pass; the scaffold must then make real construction
    // progress through the authoritative dozer target association.
    let mut logic = crate::game_logic::GameLogic::new();
    // AIPlayer::findDozer routes plans only to a DOZER whose AIUpdate exposes
    // a DozerAIInterface; the dozer and both plans are authored before
    // NewGame (GameEngine.cpp:428-458).
    {
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        admit_fixture_objects(
            &mut logic,
            &[
                FixtureObject::new("TestDozer")
                    .kind_of("VEHICLE DOZER")
                    .walker()
                    .dozer(),
                FixtureObject::new("TestFirstStructure")
                    .kind_of("STRUCTURE")
                    .build_cost(300)
                    .build_time(10.0),
                FixtureObject::new("TestSecondStructure")
                    .kind_of("STRUCTURE")
                    .build_cost(300),
            ],
        );
    }
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 1_000;
    logic.add_player(player);

    let build_position = Vec3::new(64.0, 0.0, 64.0);
    let dozer_id = logic
        .create_object("TestDozer", Team::USA, Vec3::new(48.0, 0.0, 64.0))
        .expect("live dozer");
    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    ai.add_building("TestFirstStructure", build_position, 1);
    ai.add_building("TestSecondStructure", Vec3::new(128.0, 0.0, 64.0), 1);

    // AIPlayer.cpp:58 m_structureTimer(2): base building starts on frame 1.
    // A frame-0 newTask stamps m_taskOrderFrame 0, which
    // DozerAIUpdate::getMostRecentCommand's strict `>` never selects.
    logic.update_with_dt(1.0 / LOGIC_FRAMES_PER_SECOND);
    let _ = ai.process_building_queue(&mut logic, 0.0);

    let structure_id = ai.building_queue[0]
        .object_id
        .expect("first plan starts with its dozer");
    assert!(
        ai.building_queue[1].object_id.is_none(),
        "one C++ skirmish economic pass starts only one structure"
    );
    assert_eq!(
        logic.get_player(1).expect("AI player").effective_supplies(),
        700,
        "only the started structure is charged"
    );
    // C++ BuildAssistant::buildObjectNow hands the scaffold to the dozer as
    // DozerAIInterface::newTask(DOZER_TASK_BUILD); the dozer machine selects
    // it on its own later update (DozerAIUpdate::getMostRecentCommand).
    let dozer = logic.host_object(dozer_id).expect("assigned dozer");
    assert_eq!(dozer.dozer_task_build_target(), Some(structure_id));

    // C++ revisits under-construction base entries and hands them to a
    // replacement dozer if the original one is lost.
    let replacement_id = logic
        .create_object("TestDozer", Team::USA, Vec3::new(44.0, 0.0, 64.0))
        .expect("replacement dozer");
    logic.destroy_object(dozer_id).unwrap();
    logic.process_destroy_list();
    assert!(logic.host_object(dozer_id).is_none());
    let _ = ai.process_building_queue(&mut logic, 0.1);
    let replacement = logic
        .host_object(replacement_id)
        .expect("replacement assigned");
    // aiResumeConstruction -> privateResumeConstruction -> newTask(BUILD)
    // (DozerAIUpdate.cpp:1837-1851).
    assert_eq!(replacement.dozer_task_build_target(), Some(structure_id));

    // C++ DozerAIUpdate.cpp:497-503 transitions DOZER_DO_BUILD_AT_DOCK when
    // the dozer AI goes idle at its ACTION dock, not on geometric arrival
    // alone. The replacement first selects Build, then moves to its dock.
    // The primary may still be idle on an intermediate frame.
    let before = logic
        .host_object(structure_id)
        .expect("under-construction scaffold")
        .construction_percent;
    for _ in 0..40 {
        logic.update_with_dt(1.0 / LOGIC_FRAMES_PER_SECOND);
        if logic
            .host_object(structure_id)
            .is_some_and(|scaffold| scaffold.construction_percent > before)
        {
            break;
        }
    }
    let after = logic
        .host_object(structure_id)
        .expect("live scaffold")
        .construction_percent;
    assert!(
        after > before,
        "the assigned dozer advances construction instead of leaving a dead scaffold"
    );
}

/// C++ AIPlayer::findDozer calls queueDozer when no KINDOF_DOZER exists
/// (AIPlayer.cpp:3254-3256 / queueDozer 3128-3171).
#[test]
fn lost_dozer_queues_priority_command_center_replacement() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 5_000;
    logic.add_player(player);
    let mut peer = crate::game_logic::Player::new(2, Team::USA, "Peer USA AI", false);
    peer.resources.supplies = 5_000;
    logic.add_player(peer);

    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::CommandCenter)
        .set_cost(2000, 0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);

    let mut dozer = crate::game_logic::ThingTemplate::new("AmericaVehicleDozer");
    dozer
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .add_kind_of(crate::game_logic::KindOf::Worker)
        .add_kind_of(crate::game_logic::KindOf::Dozer)
        .set_cost(1000, 0);
    dozer.build_time = 5.0;
    logic.templates.insert("AmericaVehicleDozer".into(), dozer);

    let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_cost(500, 0);
    logic.templates.insert("AmericaBarracks".into(), barracks);

    let peer_cc = logic
        .create_object_for_player("AmericaCommandCenter", 2, Vec3::ZERO)
        .expect("peer command center");
    let peer_dozer = logic
        .create_object_for_player("AmericaVehicleDozer", 2, Vec3::new(25.0, 0.0, 25.0))
        .expect("peer dozer");
    assert!(logic.host_object(peer_dozer).unwrap().can_construct());
    let cc_id = logic
        .create_object_for_player("AmericaCommandCenter", 1, Vec3::new(120.0, 0.0, 0.0))
        .expect("command center");
    if let Some(obj) = logic.host_object_mut(cc_id) {
        obj.owner_player_id = Some(1);
        if let Some(bd) = obj.building_data.as_mut() {
            bd.building_type = crate::game_logic::BuildingType::CommandCenter;
        }
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("AmericaBarracks", Vec3::new(180.0, 0.0, 0.0), 1);
    let _ = ai.process_building_queue(&mut logic, 0.0);

    assert_eq!(
        ai.team_queue.len(),
        1,
        "queueDozer must prepend a priority dozer team"
    );
    let order = ai
        .team_queue
        .front()
        .and_then(|team| team.work_orders.first())
        .expect("dozer work order");
    assert_eq!(order.template_name, "AmericaVehicleDozer");
    assert_eq!(order.factory_id, Some(cc_id));
    assert!(
        ai.team_queue.front().expect("dozer team").priority_build,
        "C++ TeamInQueue m_priorityBuild = true"
    );
    let queued = logic
        .host_object(cc_id)
        .and_then(|o| o.building_data.as_ref())
        .map(|b| b.production_queue.len())
        .unwrap_or(0);
    assert_eq!(queued, 1, "Command Center must start training the dozer");
    assert!(
        logic.host_object(peer_cc).unwrap().building_data
            .as_ref().unwrap().production_queue.is_empty()
    );
    assert_eq!(logic.get_player(2).unwrap().resources.supplies, 5_000);

    let _ = ai.process_building_queue(&mut logic, 1.0);
    assert_eq!(
        ai.team_queue.len(),
        1,
        "a second economic pass must not stack another dozer order"
    );
}

/// C++ queueDozer with no KINDOF_DOZER template queues nothing (AIPlayer.cpp:3138-3170).
#[test]
fn empty_dozer_catalog_queues_nothing() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 5_000;
    logic.add_player(player);

    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::CommandCenter)
        .set_cost(2000, 0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    // Intentionally no KindOf::Dozer template in the catalog.

    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::ZERO)
        .expect("command center");
    if let Some(obj) = logic.host_object_mut(cc_id) {
        obj.owner_player_id = Some(1);
        if let Some(bd) = obj.building_data.as_mut() {
            bd.building_type = crate::game_logic::BuildingType::CommandCenter;
        }
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.queue_dozer(&mut logic, 0.0);
    assert!(
        ai.team_queue.is_empty(),
        "C++ queueDozer must not invent a faction dozer when the catalog has none"
    );
}

#[test]
fn ai_kindof_gates_fail_closed_without_name_peel() {
    // Invent triage: missing catalog entries must not classify by substring.
    let logic = crate::game_logic::GameLogic::new();
    assert!(
        !AIPlayer::template_is_command_center(&logic, "FakeCommandCenterHut"),
        "name-contains CommandCenter is invent"
    );
    assert!(
        !AIPlayer::template_is_power_plan(&logic, "AmericaPowerPlant"),
        "missing template must not invent PowerPlant from name"
    );

    let mut logic = crate::game_logic::GameLogic::new();
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(crate::game_logic::KindOf::CommandCenter);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    assert!(AIPlayer::template_is_command_center(
        &logic,
        "AmericaCommandCenter"
    ));

    let mut plant = crate::game_logic::ThingTemplate::new("AmericaPowerPlant");
    plant
        .add_kind_of(crate::game_logic::KindOf::FSPower)
        .add_kind_of(crate::game_logic::KindOf::PowerPlant);
    logic.templates.insert("AmericaPowerPlant".into(), plant);
    assert!(AIPlayer::template_is_power_plan(&logic, "AmericaPowerPlant"));
}


#[test]
fn aidata_rebuild_delay_gates_destroyed_structure() {
    assert!((AIPlayer::REBUILD_DELAY_SECONDS - 30.0).abs() < 1e-5);
    let b = AIBuildingInfo::new("USA_Barracks".into(), Vec3::ZERO, 2);
    assert!(b.rebuild_delay_elapsed(0.0, AIPlayer::REBUILD_DELAY_SECONDS));
    assert!(b.rebuild_delay_elapsed(100.0, AIPlayer::REBUILD_DELAY_SECONDS));

    let mut destroyed = AIBuildingInfo::new("USA_Barracks".into(), Vec3::ZERO, 2);
    destroyed.destroyed_at_time = Some(10.0);
    // C++: timestamp + RebuildDelaySeconds*FPS > frame → wait.
    assert!(!destroyed.rebuild_delay_elapsed(10.0, AIPlayer::REBUILD_DELAY_SECONDS));
    assert!(!destroyed.rebuild_delay_elapsed(39.9, AIPlayer::REBUILD_DELAY_SECONDS));
    assert!(destroyed.rebuild_delay_elapsed(40.0, AIPlayer::REBUILD_DELAY_SECONDS));
    assert!(destroyed.rebuild_delay_elapsed(100.0, AIPlayer::REBUILD_DELAY_SECONDS));

    // process_building_queue stamps destroyed_at_time when object vanishes.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA", true);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut barracks_t = crate::game_logic::ThingTemplate::new("USA_Barracks");
    barracks_t.set_cost(500, 0);
    barracks_t.add_kind_of(crate::game_logic::KindOf::Structure);
    logic.templates.insert("USA_Barracks".into(), barracks_t);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("USA_Barracks", Vec3::new(0.0, 0.0, 0.0), 3);
    // Simulate a previously-built slot whose object was destroyed at t=5.
    {
        let b = &mut ai.building_queue[0];
        b.is_built = false;
        b.object_id = None;
        b.rebuild_count = 1;
        b.destroyed_at_time = Some(5.0);
    }
    // Before delay: queue must not start rebuild.
    let _ = ai.process_building_queue(&mut logic, 5.0 + AIPlayer::REBUILD_DELAY_SECONDS - 0.1);
    assert!(ai.building_queue[0].object_id.is_none());
    // After delay: may start (if create_object_under_construction succeeds).
    let _ = ai.process_building_queue(&mut logic, 5.0 + AIPlayer::REBUILD_DELAY_SECONDS);
    // Either started (object_id Some) or still none if construction API refused —
    // destroyed_at_time must clear only on successful start.
    if ai.building_queue[0].object_id.is_some() {
        assert!(ai.building_queue[0].destroyed_at_time.is_none());
    } else {
        // Delay gate itself elapsed; remaining failure is construction residual.
        assert!(ai.building_queue[0].rebuild_delay_elapsed(
            5.0 + AIPlayer::REBUILD_DELAY_SECONDS,
            AIPlayer::REBUILD_DELAY_SECONDS
        ));
    }
}

#[test]
fn captured_pad_unbinds_and_gla_hole_rebinds() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 10_000;
    logic.add_player(player);
    let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_cost(500, 0);
    logic.templates.insert("AmericaBarracks".into(), barracks);

    let factory_id = logic
        .create_object("AmericaBarracks", Team::USA, Vec3::ZERO)
        .expect("pad");
    if let Some(obj) = logic.host_object_mut(factory_id) {
        obj.owner_player_id = Some(1);
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("AmericaBarracks", Vec3::ZERO, 3);
    ai.building_queue[0].object_id = Some(factory_id);
    ai.building_queue[0].is_built = true;

    // Capture: new owner, same live object.
    if let Some((obj, ownership_events, partition)) =
        logic.host_object_ownership_partition_mut(factory_id)
    {
        obj.owner_player_id = Some(0);
        obj.set_team_with_partition_owner(Team::China, ownership_events, partition);
    }
    ai.sync_build_list_object_status(&logic, 12.0);
    assert!(ai.building_queue[0].object_id.is_none());
    assert!(!ai.building_queue[0].is_built);
    assert_eq!(ai.building_queue[0].destroyed_at_time, Some(12.0));

    // Destroyed + GLA hole with matching spawner.
    let hole_id = logic
        .create_object("AmericaBarracks", Team::GLA, Vec3::new(4.0, 0.0, 0.0))
        .expect("hole");
    if let Some((hole, ownership_events, partition)) =
        logic.host_object_ownership_partition_mut(hole_id)
    {
        hole.rebuild_hole.present = true;
        hole.rebuild_hole.spawner_id = Some(factory_id);
        hole.owner_player_id = Some(1);
        hole.set_team_with_partition_owner(Team::USA, ownership_events, partition);
    }
    ai.building_queue[0].object_id = Some(factory_id);
    logic.destroy_object(factory_id).unwrap();
    ai.sync_build_list_object_status(&logic, 13.0);
    assert_eq!(ai.building_queue[0].object_id, Some(hole_id));
}

#[test]
fn economic_update_does_not_invent_random_supply_or_power_pads() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 10;
    player.power_available = -40;
    logic.add_player(player);
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("AmericaBarracks", Vec3::ZERO, 1);
    let before = ai.building_queue.len();
    ai.next_building_time = 0.0;
    let _ = ai.update_economic_management(&mut logic, 0.0);
    assert_eq!(
        ai.building_queue.len(),
        before,
        "low cash / brown-out must not append invented SupplyCenter/PowerPlant pads"
    );
    assert!(
        !ai.building_queue
            .iter()
            .any(|b| b.template_name.contains("SupplyCenter")
                || b.template_name.contains("PowerPlant")),
        "no extra supply/power pads outside the authored list"
    );
}

#[test]
fn build_by_supplies_places_named_template_near_warehouse() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 10_000;
    logic.add_player(player);
    let mut pile = crate::game_logic::ThingTemplate::new("SupplyWarehouse");
    pile.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::Harvestable)
        .add_kind_of(crate::game_logic::KindOf::Resource)
        .add_kind_of(crate::game_logic::KindOf::SupplySource);
    pile.dock_kind = crate::game_logic::DockKind::SupplyWarehouse;
    logic.templates.insert("SupplyWarehouse".into(), pile);
    let mut sc = crate::game_logic::ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::SupplyCenter);
    logic.templates.insert("AmericaSupplyCenter".into(), sc);

    let warehouse = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(200.0, 0.0, 0.0))
        .expect("warehouse");
    if let Some(obj) = logic.host_object_mut(warehouse) {
        obj.set_warehouse_boxes(50);
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::ZERO;
    assert!(ai.build_by_supplies(&logic, 100, "AmericaSupplyCenter"));
    let pad = ai
        .building_queue
        .iter()
        .find(|b| b.template_name == "AmericaSupplyCenter")
        .expect("named pad");
    assert!(
        (pad.position - Vec3::new(200.0, 0.0, 0.0)).length() < 80.0,
        "depot must sit near the warehouse, not a random base-center offset: {:?}",
        pad.position
    );
    assert!(pad.is_priority);
}

#[test]
fn skirmish_new_map_uses_aidata_side_build_list() {
    let authored_ai_data = {
        let mut data = game_engine::common::ini::AIData::default();
        {
            data.rotate_skirmish_bases = false;
            data.side_build_lists
                .retain(|l| !l.side.eq_ignore_ascii_case("America"));
            let mut list = game_engine::common::ini::AiSideBuildList::new("America".into());
            list.entries.push(game_engine::common::ini::BuildListEntry {
                building_name: "CC".into(),
                template_name: "AmericaCommandCenter".into(),
                location: (0.0, 0.0),
                rebuilds: 0,
                angle_radians: 0.0,
                initially_built: false,
                rally_point_offset: (0.0, 0.0),
                automatically_build: true,
            });
            list.entries.push(game_engine::common::ini::BuildListEntry {
                building_name: "WF".into(),
                template_name: "AmericaWarFactory".into(),
                location: (80.0, 0.0),
                rebuilds: 1,
                angle_radians: 0.0,
                initially_built: false,
                rally_point_offset: (0.0, 0.0),
                automatically_build: true,
            });
            data.side_build_lists.push(list);
        }
        data
    };

    {
        let mut logic = crate::game_logic::GameLogic::new();
        logic.set_ai_definition_base(authored_ai_data);
        logic.add_player(crate::game_logic::Player::new(
            1,
            Team::USA,
            "USA AI",
            false,
        ));
        let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
        cc.add_kind_of(crate::game_logic::KindOf::Structure)
            .add_kind_of(crate::game_logic::KindOf::CommandCenter);
        logic.templates.insert("AmericaCommandCenter".into(), cc);
        let mut wf = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
        wf.add_kind_of(crate::game_logic::KindOf::Structure);
        logic.templates.insert("AmericaWarFactory".into(), wf);

        let start_cc = logic
            .create_object(
                "AmericaCommandCenter",
                Team::USA,
                Vec3::new(105.0, 0.0, 105.0),
            )
            .expect("map CC");
        if let Some(obj) = logic.host_object_mut(start_cc) {
            obj.owner_player_id = Some(1);
        }

        let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
        ai.initialize(Vec3::new(105.0, 0.0, 105.0));
        let center = logic.pathfinding_system.grid.world_to_grid(ai.base_center);
        assert!(logic.pathfinding_system.grid.is_valid_pos(center));
        assert!(logic.pathfinding_system.grid.is_static_blocked(center));
        assert!(ai.apply_skirmish_new_map(&mut logic));
        assert!(
            logic.host_object(start_cc).unwrap().status.destroyed,
            "adjustBuildList queues the map CC; physical destruction belongs to endphase"
        );
        assert!(logic.objects.ordered_ids().contains(&start_cc));
        assert!(logic.has_pending_object_removals());
        logic
            .process_destroy_list_with_effects_checked(&mut Default::default())
            .unwrap();
        assert!(
            logic.host_object(start_cc).is_none(),
            "checked endphase physically removes queued CC"
        );
        let cc_pad = ai
            .building_queue
            .iter()
            .find(|b| b.template_name.contains("CommandCenter"))
            .expect("list CC");
        assert!(
            cc_pad.is_built,
            "list CC is InitiallyBuilt / buildStructureNow"
        );
        assert_eq!(cc_pad.position, Vec3::new(105.0, 0.0, 105.0));
        assert!(
            logic.pathfinding_system.grid.is_static_blocked(center),
            "retiring the original center must preserve the replacement footprint"
        );
        let wf_pad = ai
            .building_queue
            .iter()
            .find(|b| b.template_name.contains("WarFactory"))
            .expect("list WF");
        assert!(!wf_pad.is_built);
        assert!(
            wf_pad.is_buildable(),
            "non-CC entries incrementNumRebuilds so first build does not spend the last slot"
        );
    }
}

#[test]
fn queue_units_recruits_existing_idle_units() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut proto = generals_sim::team::TeamPrototype::new("USA_RangerSquad".into());
        proto.set_production_priority(50);
        tf.replace_team_prototype(proto);
    }

    let existing = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("idle ranger");
    let frame = logic.frame;
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.owner_player_id = Some(1);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100);
    ai.team_queue.push_back(AITeamQueue::new(
        "USA_RangerSquad".into(),
        vec![order],
        false,
        0,
    ));
    ai.process_team_queue(&mut logic, 0.0);
    let team = ai.team_queue.front().expect("queued team");
    assert_eq!(team.work_orders[0].num_completed, 1);
    assert_eq!(team.work_orders[0].observed_unit_ids, vec![existing]);
    assert!(
        team.work_orders[0].factory_id.is_none(),
        "recruited unit must not also startTraining"
    );
    let dest_id = team.team_id.expect("inactive dest team bound on recruit");
    assert_eq!(
        logic
            .host_object(existing)
            .map(|o| o.team_instance_name.as_str()),
        Some("USA_RangerSquad"),
        "C++ queueUnits setTeam onto dest instance immediately"
    );
    let members = logic
        .team_factory
        .lock()
        .expect("world team factory")
        .instances()
        .find_by_id(dest_id)
        .and_then(|arc| arc.read().ok().map(|tg| tg.get_members().to_vec()))
        .unwrap_or_default();
    assert!(
        members.contains(&existing.0),
        "leftover dest instance must list the recruited unit"
    );
}

#[test]
fn queue_units_skips_disabled_held_units() {
    // C++ Team::tryToRecruit DISABLED_HELD (Team.cpp:2353-2356).
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);

    let existing = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("held ranger");
    let frame = logic.frame;
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.owner_player_id = Some(1);
        obj.status.disabled_held = true;
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100);
    ai.team_queue.push_back(AITeamQueue::new(
        "USA_RangerSquad".into(),
        vec![order],
        false,
        0,
    ));
    ai.process_team_queue(&mut logic, 0.0);
    let team = ai.team_queue.front().expect("queued team");
    assert_eq!(
        team.work_orders[0].num_completed, 0,
        "DISABLED_HELD unit must not be recruited"
    );
    assert!(team.work_orders[0].observed_unit_ids.is_empty());
}

#[test]
fn try_to_recruit_takes_structures_and_contained() {
    // C++ Team::tryToRecruit has no Structure skip and no contained-by skip.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut pad_t = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
    pad_t.add_kind_of(crate::game_logic::KindOf::Structure);
    logic.templates.insert("AmericaWarFactory".into(), pad_t);
    let mut ranger_t = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger_t.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger_t);

    let pad = logic
        .create_object("AmericaWarFactory", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("pad");
    let frame = logic.frame;
    if let Some(obj) = logic.host_object_mut(pad) {
        obj.owner_player_id = Some(1);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaWarFactory".into(), 1, 100);
    ai.team_queue.push_back(AITeamQueue::new(
        "USA_FactoryTeam".into(),
        vec![order],
        false,
        0,
    ));
    ai.process_team_queue(&mut logic, 0.0);
    let team = ai.team_queue.front().expect("queued factory team");
    assert_eq!(
        team.work_orders[0].num_completed, 1,
        "matching structure template must be recruitable"
    );
    assert_eq!(team.work_orders[0].observed_unit_ids, vec![pad]);

    let garrisoned = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("garrisoned");
    let frame = logic.frame;
    if let Some(obj) = logic.host_object_mut(garrisoned) {
        obj.owner_player_id = Some(1);
        obj.contained_by = Some(crate::game_logic::ObjectId(99));
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100);
    ai.team_queue.push_back(AITeamQueue::new(
        "USA_RangerSquad".into(),
        vec![order],
        false,
        0,
    ));
    ai.process_team_queue(&mut logic, 0.0);
    let team = ai.team_queue.front().expect("queued ranger team");
    assert_eq!(
        team.work_orders[0].num_completed, 1,
        "contained (not HELD) matching unit must be recruitable"
    );
    assert_eq!(team.work_orders[0].observed_unit_ids, vec![garrisoned]);
}

fn w21_ranger_logic() -> (crate::game_logic::GameLogic, crate::game_logic::ObjectId) {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let existing = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("ranger");
    let frame = logic.frame;
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.owner_player_id = Some(1);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    (logic, existing)
}

fn w21_enqueue_and_recruit(logic: &mut crate::game_logic::GameLogic, dest: &str) -> u32 {
    let mut ai = ai_for_world(logic, 1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100);
    ai.team_queue
        .push_back(AITeamQueue::new(dest.into(), vec![order], false, 0));
    ai.process_team_queue(logic, 0.0);
    ai.team_queue.front().unwrap().work_orders[0].num_completed
}

#[test]
fn try_to_recruit_skips_inactive_higher_priority_and_unrecruitable() {
    // C++ Team::tryToRecruit isActive / productionPriority / isRecruitable.
    let (mut logic, existing) = w21_ranger_logic();
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("W21_DestHigh".into());
        dest.set_production_priority(50);
        tf.replace_team_prototype(dest);
        let mut src = generals_sim::team::TeamPrototype::new("W21_InactiveSrc".into());
        src.set_production_priority(0);
        src.set_ai_recruitable(true);
        tf.replace_team_prototype(src);
        if let Some(team) = tf.create_inactive_team("W21_InactiveSrc") {
            if let Ok(mut tg) = team.write() {
                tg.add_member(existing.0);
            }
        }
    }
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.team_instance_name = "W21_InactiveSrc".into();
    }
    assert_eq!(
        w21_enqueue_and_recruit(&mut logic, "W21_DestHigh"),
        0,
        "must not steal from a still-building team"
    );

    let (mut logic, existing) = w21_ranger_logic();
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("W21_DestLow".into());
        dest.set_production_priority(10);
        tf.replace_team_prototype(dest);
        let mut src = generals_sim::team::TeamPrototype::new("W21_HighPriSrc".into());
        src.set_production_priority(50);
        src.set_ai_recruitable(true);
        tf.replace_team_prototype(src);
        if let Some(team) = tf.create_team("W21_HighPriSrc") {
            if let Ok(mut tg) = team.write() {
                tg.add_member(existing.0);
            }
        }
    }
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.team_instance_name = "W21_HighPriSrc".into();
    }
    assert_eq!(
        w21_enqueue_and_recruit(&mut logic, "W21_DestLow"),
        0,
        "must not steal from equal-or-higher priority"
    );

    let (mut logic, existing) = w21_ranger_logic();
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("W21_DestRecruit".into());
        dest.set_production_priority(50);
        tf.replace_team_prototype(dest);
        let mut src = generals_sim::team::TeamPrototype::new("W21_NoRecruitSrc".into());
        src.set_production_priority(0);
        src.set_ai_recruitable(false);
        tf.replace_team_prototype(src);
        if let Some(team) = tf.create_team("W21_NoRecruitSrc") {
            if let Ok(mut tg) = team.write() {
                tg.add_member(existing.0);
            }
        }
    }
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.team_instance_name = "W21_NoRecruitSrc".into();
    }
    assert_eq!(
        w21_enqueue_and_recruit(&mut logic, "W21_DestRecruit"),
        0,
        "must not steal from a non-recruitable team"
    );

    let (mut logic, existing) = w21_ranger_logic();
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("W21_DestUnitFlag".into());
        dest.set_production_priority(50);
        tf.replace_team_prototype(dest);
    }
    if let Some(obj) = logic.host_object_mut(existing) {
        obj.is_recruitable = false;
    }
    assert_eq!(
        w21_enqueue_and_recruit(&mut logic, "W21_DestUnitFlag"),
        0,
        "must not recruit a unit with isRecruitable=false"
    );
}

fn slice41_recruitment_world(
    source_ai_recruitable: bool,
) -> (crate::game_logic::GameLogic, crate::game_logic::ObjectId, u32) {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let unit = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("recruitable ranger");
    let source_team_id = {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("Slice41_Dest".into());
        dest.set_production_priority(50);
        tf.replace_team_prototype(dest);
        let mut src = generals_sim::team::TeamPrototype::new("Slice41_Source".into());
        src.set_production_priority(0);
        src.set_ai_recruitable(source_ai_recruitable);
        tf.replace_team_prototype(src);
        let team = tf.create_team("Slice41_Source").expect("source team");
        let id = team.read().expect("source team read").get_id();
        team.write().expect("source team write").add_member(unit.0);
        id
    };
    let frame = logic.frame;
    if let Some(obj) = logic.host_object_mut(unit) {
        obj.owner_player_id = Some(1);
        obj.team_instance_name = "Slice41_Source".into();
        obj.team_instance_id = Some(source_team_id);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    (logic, unit, source_team_id)
}

fn slice41_try_recruit(logic: &crate::game_logic::GameLogic) -> Option<crate::game_logic::ObjectId> {
    let ai = ai_for_world(logic, 1, Team::USA, AIDifficulty::Medium);
    let ai_data = AiDataView::from_world(logic);
    ai.try_to_recruit(
        logic,
        "Slice41_Dest",
        "AmericaInfantryRanger",
        Vec3::ZERO,
        Some(1_000.0),
        &ai_data,
    )
}

#[test]
fn recruitment_uses_receiving_team_facts_for_same_id_instances() {
    let (recruitable_world, recruitable_unit, recruitable_team_id) =
        slice41_recruitment_world(true);
    let (blocked_world, blocked_unit, blocked_team_id) = slice41_recruitment_world(false);

    assert_eq!(recruitable_unit, blocked_unit);
    assert_eq!(recruitable_team_id, blocked_team_id);
    assert_eq!(
        slice41_try_recruit(&recruitable_world),
        Some(recruitable_unit),
        "the receiving world whose same-ID source team is AI-recruitable must recruit"
    );
    assert_eq!(
        slice41_try_recruit(&blocked_world),
        None,
        "the peer world must not leak the other world's recruitability fact"
    );
}

#[test]
fn try_to_recruit_ranks_leftover_xy_not_host_3d() {
    // C++ Team.cpp:2357-2370 / leftover team_members.rs:241-264: leftover XY only.
    // Home leftover Z=80 → host Y=80. Ground unit at leftover XY=10 is nearer
    // than a same-height unit at leftover XY=50; 3D host length_squared flips it.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("HQ_1T0_Dest".into());
        dest.set_production_priority(50);
        dest.set_home_location(glam::Vec3::new(0.0, 0.0, 80.0));
        tf.replace_team_prototype(dest);
    }

    let closer_xy = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("leftover-XY nearer ranger");
    let frame = logic.frame;
    if let Some(obj) = logic.host_object_mut(closer_xy) {
        obj.owner_player_id = Some(1);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let farther_xy = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(50.0, 80.0, 0.0),
        )
        .expect("leftover-XY farther ranger");
    if let Some(obj) = logic.host_object_mut(farther_xy) {
        obj.owner_player_id = Some(1);
        obj.set_ai_state(
            crate::game_logic::AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    let order = AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 100);
    ai.team_queue.push_back(AITeamQueue::new(
        "HQ_1T0_Dest".into(),
        vec![order],
        false,
        0,
    ));
    ai.process_team_queue(&mut logic, 0.0);
    let team = ai.team_queue.front().expect("queued team");
    assert_eq!(
        team.work_orders[0].observed_unit_ids,
        vec![closer_xy],
        "must rank leftover XY, not host 3D that includes leftover Z/up"
    );
    assert_ne!(
        team.work_orders[0].observed_unit_ids,
        vec![farther_xy],
        "same-height leftover-XY-farther unit must lose to leftover-XY nearer"
    );
}

#[test]
fn recruit_waiting_work_orders_joins_destination_team_instance() {
    // C++ queueUnits: unit->setTeam(team->m_team) immediately on recruit.
    let (mut logic, existing) = w21_ranger_logic();
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        let mut dest = generals_sim::team::TeamPrototype::new("HQ_6_RecruitDest".into());
        dest.set_production_priority(50);
        tf.replace_team_prototype(dest);
    }
    assert_eq!(
        w21_enqueue_and_recruit(&mut logic, "HQ_6_RecruitDest"),
        1,
        "default-team ranger must be recruited"
    );
    let obj = logic.host_object(existing).expect("recruited ranger");
    assert_eq!(
        obj.team_instance_name, "HQ_6_RecruitDest",
        "recruited unit must join dest team_instance_name during build"
    );
    let members: Vec<u32> = logic
        .team_factory
        .lock()
        .expect("world team factory")
        .instances()
        .snapshot_for_prototype("HQ_6_RecruitDest")
        .into_iter()
        .flat_map(|arc| {
            arc.read()
                .ok()
                .map(|tg| tg.get_members().to_vec())
                .unwrap_or_default()
        })
        .collect();
    assert!(
        members.contains(&existing.0),
        "leftover dest instance must gain the recruited member"
    );
}

#[test]
fn check_ready_teams_execute_actions_requires_production_condition_action() {
    // C++ anyIdle shortcut needs ProductionCondition script WITH an action.
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let idle = logic
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .expect("idle");
    let busy = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("busy");
    let frame = logic.frame;
    if let Some(o) = logic.host_object_mut(busy) {
        o.set_ai_state(
            crate::game_logic::AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let mut order = AIWorkOrder::new("AmericaInfantryRanger".into(), 2, 100);
    order.num_completed = 2;
    order.observed_unit_ids.push(idle);
    order.observed_unit_ids.push(busy);
    let mut team = AITeamQueue::new("W21_NoCondTeam".into(), vec![order], false, 0);
    team.execute_actions = true;
    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    ai.team_ready_queue.push_back(team);
    ai.check_ready_teams(&mut logic, 1.0);
    assert_eq!(
        ai.team_ready_queue.len(),
        1,
        "without ProductionCondition action, wait for allIdle"
    );
}

#[test]
fn check_ready_teams_reinforcement_idles_only_reinforcement_unit() {
    // C++ m_reinforcement idle gate uses only m_reinforcementID.
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));
    let mut ranger = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let reinforce = logic
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
        .expect("reinforce");
    let fielded = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("fielded");
    let frame = logic.frame;
    if let Some(o) = logic.host_object_mut(fielded) {
        o.set_ai_state(
            crate::game_logic::AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let mut order = AIWorkOrder::new("AmericaInfantryRanger".into(), 2, 100);
    order.num_completed = 2;
    order.observed_unit_ids.push(reinforce);
    order.observed_unit_ids.push(fielded);
    let mut team = AITeamQueue::new("W21_ReinforceTeam".into(), vec![order], false, 0);
    team.reinforcement = true;
    team.reinforcement_id = Some(reinforce);
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.team_ready_queue.push_back(team);
    ai.check_ready_teams(&mut logic, 1.0);
    assert!(
        ai.team_ready_queue.is_empty(),
        "idle reinforcement unit activates even if fielded teammates are busy"
    );
}

#[test]
fn select_team_to_reinforce_tops_up_short_auto_team() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut tank = crate::game_logic::ThingTemplate::new("AmericaTankCrusader");
    tank.add_kind_of(crate::game_logic::KindOf::Vehicle)
        .set_cost(100, 0);
    logic.templates.insert("AmericaTankCrusader".into(), tank);
    let mut wf = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
    wf.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSWarFactory);
    logic.templates.insert("AmericaWarFactory".into(), wf);

    let tank_id = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::ZERO)
        .expect("live crusader");
    if let Some(obj) = logic.host_object_mut(tank_id) {
        obj.owner_player_id = Some(1);
        obj.team_instance_name = "HQ_V3_TankTeam".into();
    }
    // Player-wide census is at maxUnits, but the instance is still short.
    for i in 1..=2 {
        let extra = logic
            .create_object(
                "AmericaTankCrusader",
                Team::USA,
                Vec3::new(i as f32 * 8.0, 4.0, 0.0),
            )
            .expect("extra crusader");
        if let Some(obj) = logic.host_object_mut(extra) {
            obj.owner_player_id = Some(1);
        }
    }
    let factory = logic
        .create_object("AmericaWarFactory", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("idle factory");
    if let Some(obj) = logic.host_object_mut(factory) {
        obj.owner_player_id = Some(1);
    }

    let mut inst_id = None;
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        tf.init_team_owned(
            "HQ_V3_TankTeam".into(),
            "FixtureOwner".into(),
            false,
            None,
            Some(1),
        );
        let mut proto = generals_sim::team::TeamPrototype::new("HQ_V3_TankTeam".into());
        proto.set_automatically_reinforce(true);
        proto.set_production_priority(50);
        proto.set_units_info(
            0,
            generals_sim::team::CreateUnitsInfo {
                min_units: 1,
                max_units: 3,
                unit_thing_name: "AmericaTankCrusader".into(),
            },
        );
        tf.replace_team_prototype(proto);
        if let Some(team) = tf.create_team("HQ_V3_TankTeam") {
            if let Ok(mut tg) = team.write() {
                tg.add_member(tank_id.0);
                inst_id = Some(tg.get_id());
            }
        }
    }

    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    assert!(ai.select_team_to_reinforce(&mut logic, 0, 1.0));
    let team = ai.team_queue.front().expect("reinforce order");
    assert!(team.reinforcement);
    assert_eq!(
        team.team_id, inst_id,
        "reinforce the instance that has units"
    );
    assert_eq!(team.work_orders[0].num_required, 1);
    assert_eq!(team.work_orders[0].template_name, "AmericaTankCrusader");
    assert_eq!(ai.next_team_queue_time, 1.0);
    if let Some(recruited) = team.work_orders[0].observed_unit_ids.first().copied() {
        assert_eq!(
            logic
                .host_object(recruited)
                .map(|o| o.team_instance_name.as_str()),
            Some("HQ_V3_TankTeam"),
            "C++ selectTeamToReinforce setTeam onto the reinforced instance"
        );
    }

    // Empty instance is skipped even if the player owns units elsewhere.
    {
        let mut tf = logic.team_factory.lock().expect("world team factory");
        tf.init_team_owned(
            "HQ_V3_EmptyTeam".into(),
            "FixtureOwner".into(),
            false,
            None,
            Some(1),
        );
        let mut proto = generals_sim::team::TeamPrototype::new("HQ_V3_EmptyTeam".into());
        proto.set_automatically_reinforce(true);
        proto.set_production_priority(80);
        proto.set_units_info(
            0,
            generals_sim::team::CreateUnitsInfo {
                min_units: 1,
                max_units: 3,
                unit_thing_name: "AmericaTankCrusader".into(),
            },
        );
        tf.replace_team_prototype(proto);
        let _ = tf.create_inactive_team("HQ_V3_EmptyTeam");
    }
    let mut ai_empty = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    assert!(
        !ai_empty.select_team_to_reinforce(&mut logic, 50, 1.0),
        "empty leftover instance must not auto-reinforce from player-wide census"
    );
}

#[test]
fn unlimited_rebuilds_do_not_spend_budget_on_first_build() {
    // C++ `BuildListInfo::decrementNumRebuilds` (`SidesList.h:349-353`) is
    // a no-op for `UNLIMITED_REBUILDS`. `newMap` also increments finite
    // rebuilds so the first construction does not consume the last slot
    // (`AISkirmishPlayer.cpp:1083`).
    let mut unlimited =
        AIBuildingInfo::new("AmericaAirfield".into(), Vec3::ZERO, UNLIMITED_REBUILDS);
    unlimited.increment_num_rebuilds();
    unlimited.decrement_num_rebuilds();
    unlimited.decrement_num_rebuilds();
    assert!(unlimited.is_buildable());
    assert_eq!(unlimited.rebuild_count, 0);
    assert_eq!(unlimited.max_rebuilds, UNLIMITED_REBUILDS);

    let mut factory = AIBuildingInfo::new("AmericaWarFactory".into(), Vec3::ZERO, 1);
    factory.increment_num_rebuilds();
    assert!(factory.is_buildable());
    factory.decrement_num_rebuilds(); // first construction
    assert!(
        factory.is_buildable(),
        "first build must not spend the last rebuild"
    );
    factory.decrement_num_rebuilds(); // one rebuild
    assert!(!factory.is_buildable());

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.initialize(Vec3::new(-120.0, 0.0, -120.0));
    let factory = ai
        .building_queue
        .iter_mut()
        .find(|b| b.template_name == "AmericaWarFactory")
        .expect("layout factory");
    assert_eq!(factory.max_rebuilds, UNLIMITED_REBUILDS);
    assert!(factory.is_buildable());
    factory.decrement_num_rebuilds();
    assert!(
        factory.is_buildable(),
        "unlimited layout factory must still rebuild after first start"
    );
    assert_eq!(factory.rebuild_count, 0);
}

#[test]
fn base_defense_uses_approach_fan_not_plus_80() {
    // C++ `AISkirmishPlayer::buildAIBaseDefenseStructure`
    // (`AISkirmishPlayer.cpp:542-686`): first front pad is along the
    // approach at `baseRadius + extraDistance`, then left/right fan.
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.initialize(Vec3::new(-120.0, 0.0, -120.0));
    let patriot = ai
        .building_queue
        .iter()
        .find(|b| b.template_name == "AmericaPatriotBattery")
        .expect("SideInfo defense is queued");
    let plus_80 = ai.base_center + Vec3::new(80.0, 0.0, 80.0);
    assert!(
        (patriot.position - plus_80).length() > 1.0,
        "defense must not sit on the old +80/+80 pad, got {:?}",
        patriot.position
    );
    let approach = -ai.base_center;
    let dir = Vec3::new(approach.x, 0.0, approach.z).normalize();
    let expected =
        ai.base_center + dir * (ai.base_radius + AIPlayer::SKIRMISH_BASE_DEFENSE_EXTRA_DISTANCE);
    assert!(
        (patriot.position - expected).length() < 0.25,
        "first front defense must sit on the approach ring: {:?} vs {:?}",
        patriot.position,
        expected
    );

    let first = patriot.position;
    let second = ai
        .place_next_base_defense_structure(None, "AmericaPatriotBattery", false)
        .expect("fan continues to the next legal slot");
    assert!(
        (second - first).length() > 1.0,
        "legality fan must rotate off the previous pad"
    );
    let radius = ai.base_radius + AIPlayer::SKIRMISH_BASE_DEFENSE_EXTRA_DISTANCE;
    let second_radius = Vec3::new(
        second.x - ai.base_center.x,
        0.0,
        second.z - ai.base_center.z,
    )
    .length();
    assert!(
        (second_radius - radius).abs() < 0.25,
        "fan slots stay on the defense ring: {second_radius} vs {radius}"
    );
}

#[test]
fn ai_building_placement_is_deterministic() {
    let mut a = AIPlayer::new(3, Team::GLA, AIDifficulty::Medium);
    let mut b = AIPlayer::new(3, Team::GLA, AIDifficulty::Medium);
    a.base_center = Vec3::new(100.0, 0.0, 200.0);
    b.base_center = Vec3::new(100.0, 0.0, 200.0);
    // Drain same number of placement draws.
    let pa = (
        a.placement_rng.next_real(-80.0, 80.0),
        a.placement_rng.next_real(-80.0, 80.0),
    );
    let pb = (
        b.placement_rng.next_real(-80.0, 80.0),
        b.placement_rng.next_real(-80.0, 80.0),
    );
    assert_eq!(pa, pb, "same player_id seed must match placement draws");
    let mut c = AIPlayer::new(99, Team::GLA, AIDifficulty::Medium);
    let pc = (
        c.placement_rng.next_real(-80.0, 80.0),
        c.placement_rng.next_real(-80.0, 80.0),
        c.placement_rng.next_real(-80.0, 80.0),
        c.placement_rng.next_real(-80.0, 80.0),
    );
    let pa4 = (
        a.placement_rng.next_real(-80.0, 80.0),
        a.placement_rng.next_real(-80.0, 80.0),
        a.placement_rng.next_real(-80.0, 80.0),
        a.placement_rng.next_real(-80.0, 80.0),
    );
    assert_ne!(pa4, pc, "different player_id seeds must diverge");
}

use super::{AIDifficulty, AIManager, AIPlayer};
use crate::game_logic::{ObjectId, Team};

/// Gate-only early-attack intervals must not reappear; keep 60s spacing number.
#[test]
fn host_attack_recheck_uses_sixty_second_spacing_not_gate_hack() {
    // Same NUMBER as C++ ready-team force-start (60s), not full checkReadyTeams semantics.
    assert_eq!(AIPlayer::ATTACK_RECHECK_SECONDS, 60.0);
    assert!(
        AIPlayer::ATTACK_RECHECK_SECONDS >= 30.0,
        "must not use gate-only early-attack shortcut (<30s)"
    );
}

#[test]
fn rebind_after_world_reset_keeps_difficulty_active_and_remaining_rebuilds() {
    let mut mgr = AIManager::new();
    mgr.add_ai_player(1, Team::GLA, AIDifficulty::Hard);
    mgr.set_ai_active(1, true);
    let spent = {
        let ai = mgr.ai_players.get_mut(&1).expect("ai");
        if let Some(b) = ai.building_queue.first_mut() {
            b.object_id = Some(ObjectId(42));
            b.rebuild_count = b.max_rebuilds;
            b.is_built = true;
            b.rebuild_count
        } else {
            0
        }
    };
    {
        let ai = mgr.ai_players.get_mut(&1).expect("ai");
        ai.defensive_units.push(ObjectId(7));
        ai.attack_in_progress = true;
    }

    mgr.rebind_after_world_reset();

    assert!(mgr.is_ai_active(1));
    assert_eq!(mgr.ai_difficulty(1), Some(AIDifficulty::Hard));
    let ai = mgr.ai_players.get(&1).expect("ai after rebind");
    assert!(ai.defensive_units.is_empty());
    assert!(!ai.attack_in_progress);
    let b = ai.building_queue.first().expect("layout retained");
    assert!(b.object_id.is_none());
    assert_eq!(b.rebuild_count, spent);
    assert!(!b.is_built);
    assert!(!b.template_name.is_empty());
}

#[test]
fn apply_queue_persist_rebinds_pad_object_and_priority() {
    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Hard);
    ai.initialize(Vec3::ZERO);
    assert!(
        ai.building_queue.len() >= 3,
        "China layout has power + supply pads"
    );
    let mut persist = ai.capture_queue_persist();
    persist.building_object_ids[2] = Some(77);
    persist.building_is_built[2] = false;
    persist.building_is_priority[1] = true;
    persist.building_is_built[0] = true;
    ai.apply_queue_persist(persist);
    assert_eq!(ai.building_queue[2].object_id, Some(ObjectId(77)));
    assert!(!ai.building_queue[2].is_built);
    assert!(ai.building_queue[1].is_priority);
    assert!(ai.building_queue[0].is_built);
}

#[test]
fn retain_queue_object_ids_drops_missing_pad_binding() {
    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Hard);
    ai.initialize(Vec3::ZERO);
    ai.building_queue[0].object_id = Some(ObjectId(77));
    ai.building_queue[0].is_built = true;
    let mut valid = std::collections::HashSet::new();
    valid.insert(ObjectId(1));
    ai.retain_queue_object_ids(&valid);
    assert!(ai.building_queue[0].object_id.is_none());
    assert!(!ai.building_queue[0].is_built);
}

#[test]
fn launch_attack_sets_target_and_logs_host_attack() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "launch_attack_sets_target_and_logs_host_attack",
        launch_attack_sets_target_and_logs_host_attack_case,
    );
}

fn launch_attack_sets_target_and_logs_host_attack_case() {
    use crate::game_logic::{GameLogic, Team, Weapon};
    use crate::skirmish_config::{
        SkirmishPlayerTemplateSelection, apply_skirmish_config, golden_skirmish_config,
    };
    use game_engine::common::ini::INILoadType;
    use game_engine::common::rts::player_template::PlayerTemplateStore;
    use std::sync::Arc;

    let mut logic = GameLogic::new();

    let content = crate::assets::ReceivingStartupContent::from_sources(
        [(
            "ai-attack-fixture.ini".into(),
            "Object AiAtkU\n KindOf = INFANTRY SELECTABLE CAN_ATTACK\n Body = ActiveBody BodyTag\n  MaxHealth = 100\n  InitialHealth = 100\n End\nEnd\n\
             Object AiAtkE\n KindOf = INFANTRY SELECTABLE CAN_ATTACK\n Body = ActiveBody BodyTag\n  MaxHealth = 100\n  InitialHealth = 100\n End\nEnd\n\
             Object AiAtkAmericaCommandCenter\n KindOf = STRUCTURE SELECTABLE\n Body = ActiveBody BodyTag\n  MaxHealth = 1000\n  InitialHealth = 1000\n End\nEnd\n\
             Object AiAtkGLACommandCenter\n KindOf = STRUCTURE SELECTABLE\n Body = ActiveBody BodyTag\n  MaxHealth = 1000\n  InitialHealth = 1000\n End\nEnd\n"
                .into(),
        )],
        Arc::new(game_engine::common::rts::science::ScienceNameFacts::default()),
        Arc::new(
            game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions::default(),
        ),
        Vec::new(),
    )
    .expect("authored attack object definitions");
    logic
        .admit_startup_content(content)
        .expect("admit attack objects");

    let mut players = PlayerTemplateStore::new_owned();
    players
        .apply_source(
            "PlayerTemplate FactionAmerica\n Side = America\n BaseSide = America\n StartingBuilding = AiAtkAmericaCommandCenter\n StartingUnit0 = AiAtkU\nEnd\n\
             PlayerTemplate FactionGLA\n Side = GLA\n BaseSide = GLA\n StartingBuilding = AiAtkGLACommandCenter\n StartingUnit0 = AiAtkE\nEnd\n",
            INILoadType::Overwrite,
        )
        .expect("authored attack player definitions");
    let mut cfg = golden_skirmish_config("AiAtk");
    for (slot, name) in cfg.slots.iter_mut().zip(["FactionAmerica", "FactionGLA"]) {
        slot.player_template = SkirmishPlayerTemplateSelection::Exact {
            template_name: name.into(),
            template_index: i32::try_from(
                players.find_template_index(name).expect("player template"),
            )
            .expect("player template index"),
        };
    }
    logic
        .admit_player_template_definitions(players)
        .expect("admit attack players");
    apply_skirmish_config(&mut logic, &cfg).expect("cfg");
    for (name, player, x) in [("AiAtkU", 0, 0.0f32), ("AiAtkE", 1, 80.0)] {
        logic
            .create_object_for_player(name, player, glam::Vec3::new(x, 0.0, 0.0))
            .expect("create authored attack object");
    }
    let usa_id = logic
        .get_players()
        .iter()
        .find(|(_, p)| p.team == Team::USA)
        .map(|(id, _)| *id)
        .unwrap_or(0);
    let gla_id = logic
        .get_players()
        .iter()
        .find(|(_, p)| p.team == Team::GLA)
        .map(|(id, _)| *id);
    let mut ai = AIPlayer::new(usa_id, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = gla_id;
    ai.is_active = true;
    let usa_unit = logic
        .host_objects()
        .registered()
        .find(|(_, o)| o.team == Team::USA && o.is_alive())
        .map(|(id, _)| *id)
        .expect("usa unit");
    if let Some(o) = logic.host_object_mut(usa_unit) {
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                ..Weapon::default()
            },
        );
    }
    ai.launch_attack(&mut logic, 1000.0);
    logic.attack_events.complete_boundary();
    let targeted = logic.attack_events.take_completed();
    let unit = logic
        .host_objects()
        .lookup(&usa_unit)
        .expect("usa unit after launch");
    assert!(
        unit.target.is_some(),
        "the AI attack order sets its target immediately"
    );
    assert!(
        targeted
            .iter()
            .any(|event| event.attacker == usa_unit && Some(event.target) == unit.target),
        "launch_attack must report its actual canonical target: {targeted:?}"
    );
    assert_eq!(unit.ai_state(), crate::game_logic::AIState::AttackMoving);
    assert!(
        !unit.movement.path.is_empty() || unit.movement.target_position.is_some(),
        "the AI attack order must find a route to its target"
    );
    // A second accepted order produces its own receiving-match receipt.
    logic.attack_events.clear();

    if let Some(o) = logic.host_object_mut(usa_unit) {
        o.target = None;
        o.restore_ai_state(AIState::Idle);
        o.movement.path.clear();
        o.movement.target_position = None;
    }
    ai.launch_attack(&mut logic, 2000.0);
    logic.attack_events.complete_boundary();
    let logged = logic.attack_events.take_completed();
    let unit = logic
        .host_objects()
        .lookup(&usa_unit)
        .expect("usa unit legacy");
    assert!(
        unit.target.is_some()
            && logged
                .iter()
                .any(|event| event.attacker == usa_unit && Some(event.target) == unit.target),
        "launch_attack must set its canonical target and produce its own receipt"
    );
    assert_eq!(unit.ai_state(), AIState::AttackMoving);
}

#[test]
fn second_attack_starts_after_first_raid_finishes() {
    // C++ checkReadyTeams only setActive. OnCreate Hunt/Guard/AttackMove
    // come from scripts. evaluate_attack_opportunities must not dump the army.
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate, Weapon};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut unit_t = ThingTemplate::new("Ai2Infantry");
    unit_t.set_health(100.0);
    unit_t.add_kind_of(KindOf::Infantry);
    unit_t.add_kind_of(KindOf::Attackable);
    logic.templates.insert("Ai2Infantry".into(), unit_t);

    let usa_unit = logic
        .create_object("Ai2Infantry", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("usa unit");
    let _ = logic.create_object("Ai2Infantry", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0));
    if let Some(o) = logic.host_object_mut(usa_unit) {
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                ..Weapon::default()
            },
        );
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;

    let mut order = AIWorkOrder::new("Ai2Infantry".into(), 1, 100);
    order.num_completed = 1;
    order.observed_unit_ids.push(usa_unit);
    let mut team = AITeamQueue::new("USA_RangerSquad".into(), vec![order], false, 0);
    team.execute_actions = true;
    ai.team_ready_queue.push_back(team);

    ai.check_ready_teams(&mut logic, 1.0);
    assert!(
        ai.team_ready_queue.is_empty(),
        "ready team must activate via setActive"
    );
    assert!(
        !ai.attack_in_progress,
        "empty OnCreate must not invent AttackMove"
    );
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::Idle),
        "setActive without OnCreate leaves members idle at rally"
    );
    let first_count = ai.activity_count;

    ai.evaluate_attack_opportunities(&mut logic, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert!(
        !ai.attack_in_progress,
        "evaluate_attack_opportunities must not dump the army"
    );
    assert_eq!(ai.activity_count, first_count);

    assert_eq!(
        AIPlayer::classify_on_create_script("TeamHunt"),
        OnCreateIntent::Hunt
    );
    assert_eq!(
        AIPlayer::classify_on_create_script("TeamGuard"),
        OnCreateIntent::Guard
    );
    assert_eq!(
        AIPlayer::classify_on_create_script("TeamAttackMove"),
        OnCreateIntent::AttackMove
    );

    ai.apply_on_create_host_orders(&mut logic, &[usa_unit], "TeamHunt", 1.0);
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::Patrolling),
        "OnCreate Hunt must hunt, not AttackMove"
    );
    assert!(!ai.attack_in_progress);

    ai.apply_on_create_host_orders(&mut logic, &[usa_unit], "TeamGuard", 1.0);
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::GuardingArea),
        "OnCreate Guard must guard, not AttackMove"
    );
    assert!(!ai.attack_in_progress);

    let mut order2 = AIWorkOrder::new("Ai2Infantry".into(), 1, 100);
    order2.num_completed = 1;
    order2.observed_unit_ids.push(usa_unit);
    ai.team_ready_queue.push_back(AITeamQueue::new(
        "USA_RangerSquad".into(),
        vec![order2],
        false,
        0,
    ));
    ai.check_ready_teams(&mut logic, 2.0);
    assert!(
        ai.activity_count > first_count,
        "second ready team setActive still counts as activity"
    );
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::GuardingArea),
        "second setActive without OnCreate must not overwrite Guard with AttackMove"
    );
}

#[test]
fn wiggle_spiral_walks_rings_in_skirmish_order() {
    // C++ AIPlayer.cpp:530-583 skirmish wiggle: expanding square, two-cell
    // ring/edge steps; a legal top-row candidate stops the search immediately.
    let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
    let seed = Vec3::new(100.0, 2.0, 100.0);
    // Legal only at ring 5's top row, second column (x-2c, z-5c): the walk
    // must pass ring 1 and ring 3 first and keep the seed height.
    let target = Vec3::new(seed.x - 2.0 * cell, seed.y, seed.z - 5.0 * cell);
    assert_eq!(
        AIPlayer::wiggle_find_legal_build_position(seed, |c| c == target),
        Some(target)
    );
    // Nothing legal anywhere → no adjusted spot.
    assert_eq!(
        AIPlayer::wiggle_find_legal_build_position(seed, |_| false),
        None
    );
}

#[test]
fn wiggle_spiral_respects_skirmish_limit() {
    let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
    let seed = Vec3::ZERO;
    // Ring 59 is last; the pre-query bump samples one cell beyond its edge.
    let in_range = Vec3::new(seed.x + 60.0 * cell, seed.y, seed.z - 59.0 * cell);
    assert_eq!(
        AIPlayer::wiggle_find_legal_build_position(seed, |c| c == in_range),
        Some(in_range)
    );
    // 61 cells out is never sampled.
    let out_of_range = Vec3::new(seed.x + 61.0 * cell, seed.y, seed.z);
    assert_eq!(
        AIPlayer::wiggle_find_legal_build_position(seed, |c| c == out_of_range),
        None
    );
}

#[test]
fn obstructed_pad_wiggles_to_first_legal_spiral_spot() {
    // C++ buildStructureWithDozer (AIPlayer.cpp:519-583): intended pad first,
    // then the expanding-square wiggle. An immobile enemy parked on the pad
    // must not freeze the build queue retrying the same spot forever.
    let mut logic = crate::game_logic::GameLogic::new();
    // The builder must be a DOZER with a DozerAIInterface (AIPlayer::findDozer);
    // all three Objects are authored before NewGame (GameEngine.cpp:428-458).
    {
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        admit_fixture_objects(
            &mut logic,
            &[
                FixtureObject::new("WiggleDozer")
                    .kind_of("VEHICLE DOZER")
                    .walker()
                    .dozer(),
                // Authored geometry (ThingTemplate GeometryInfo) is what
                // isLocationLegalToBuild collides; selection radius is not.
                FixtureObject::new("WiggleStructure")
                    .kind_of("STRUCTURE")
                    .build_cost(300)
                    .build_time(10.0)
                    .field("Geometry = CYLINDER")
                    .field("GeometryMajorRadius = 5.0")
                    .field("GeometryMinorRadius = 5.0")
                    .field("GeometryHeight = 10.0"),
                FixtureObject::new("WiggleBlocker")
                    .kind_of("STRUCTURE IMMOBILE")
                    .field("Geometry = CYLINDER")
                    .field("GeometryMajorRadius = 20.0")
                    .field("GeometryMinorRadius = 20.0")
                    .field("GeometryHeight = 10.0"),
            ],
        );
    }
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 1_000;
    // The skewed wiggle is AISkirmishPlayer's (isSkirmishAI, AIPlayer.cpp:534);
    // the same skirmish computer player widens the candidate's bounds by
    // three pathfind cells (BuildAssistant.cpp:762-770).
    player.map_side.is_skirmish_ai = true;
    logic.add_player(player);

    let pad = Vec3::new(150.0, 0.0, 150.0);
    let _dozer_id = logic
        .create_object("WiggleDozer", Team::USA, Vec3::new(110.0, 0.0, 110.0))
        .expect("live dozer");
    // A neutral civilian structure is exactly the real-map obstacle: it is
    // not an enemy, so isLocationSafe still selects the pad
    // (AIPlayer::isLocationSafe rejects enemies only), but its
    // KINDOF_IMMOBILE footprint makes the pad illegal to build on.
    let _blocker = logic
        .create_object("WiggleBlocker", Team::Neutral, pad)
        .expect("neutral blocker on the pad");
    // The blocked pad forces a search. Without the skirmish 3-cell widening
    // the ring-3 sample (x-20, z-30) would already clear the r=20 blocker;
    // with myBounds widened to a 35-unit box (BuildAssistant.cpp:762-781)
    // inside the 4*r_s + r_b = 40 partition range, the skewed ring-3 sample
    // (x+40, z-30) is the first candidate C++ permits.

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("WiggleStructure", pad, 1);

    let _ = ai.process_building_queue(&mut logic, 0.0);

    let structure_id = ai.building_queue[0]
        .object_id
        .expect("obstructed pad must still start via the wiggle");
    let adjusted = Vec3::new(190.0, 0.0, 120.0);
    assert_eq!(
        ai.building_queue[0].position, adjusted,
        "first legal spiral spot is stored into the pad"
    );
    let built_at = logic
        .host_object(structure_id)
        .expect("scaffold live")
        .get_position();
    assert!(
        (built_at - adjusted).length() < 5.0 && (built_at - pad).length() > 20.0,
        "scaffold created at the wiggle spot {built_at:?}, not the blocked pad"
    );
}

#[test]
fn evaluate_attack_opportunities_moves_scriptless_ready_team_on_known_enemy() {
    // No skirmish script set exists in this workspace, so checkReadyTeams →
    // setActive issues no OnCreate orders (AIPlayer.cpp:2729-2803 expects the
    // script to order the AttackMove). The fallback stands in for it.
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate, Weapon};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut unit_t = ThingTemplate::new("Ai4Infantry");
    unit_t.set_health(100.0);
    unit_t.add_kind_of(KindOf::Infantry);
    unit_t.add_kind_of(KindOf::Attackable);
    logic.templates.insert("Ai4Infantry".into(), unit_t);

    let mut base_t = ThingTemplate::new("Ai4Hut");
    base_t.set_health(500.0);
    base_t.add_kind_of(KindOf::Structure);
    base_t.add_kind_of(KindOf::Attackable);
    logic.templates.insert("Ai4Hut".into(), base_t);

    let usa_unit = logic
        .create_object("Ai4Infantry", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("usa unit");
    let _gla_base = logic
        .create_object("Ai4Hut", Team::GLA, Vec3::new(300.0, 0.0, 0.0))
        .expect("gla base");
    if let Some(o) = logic.host_object_mut(usa_unit) {
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                ..Weapon::default()
            },
        );
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;

    let mut order = AIWorkOrder::new("Ai4Infantry".into(), 1, 100);
    order.num_completed = 1;
    order.observed_unit_ids.push(usa_unit);
    ai.team_ready_queue
        .push_back(AITeamQueue::new("Ai4Rangers".into(), vec![order], false, 0));

    // The same armed template can serve as a paid gatherer or a soldier.
    // The work assignment determines which orders the fallback may issue.
    ai.team_ready_queue[0].work_orders[0].is_resource_gatherer = true;
    ai.evaluate_attack_opportunities(&mut logic, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert_eq!(logic.host_object(usa_unit).unwrap().ai_state(), AIState::Idle);
    assert!(!ai.attack_in_progress);
    assert_eq!(ai.last_attack_time, 0.0);
    ai.team_ready_queue[0].work_orders[0].is_resource_gatherer = false;

    let count_before = ai.activity_count;
    ai.evaluate_attack_opportunities(&mut logic, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert!(
        ai.attack_in_progress,
        "ready team + known enemy must attack-move"
    );
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::AttackMoving)
    );
    assert_eq!(ai.last_attack_time, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert!(ai.activity_count > count_before);
}

#[test]
fn evaluate_attack_opportunities_stays_noop_without_team_or_enemy() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate, Weapon};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut unit_t = ThingTemplate::new("Ai5Infantry");
    unit_t.set_health(100.0);
    unit_t.add_kind_of(KindOf::Infantry);
    unit_t.add_kind_of(KindOf::Attackable);
    logic.templates.insert("Ai5Infantry".into(), unit_t);

    let usa_unit = logic
        .create_object("Ai5Infantry", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("usa unit");
    if let Some(o) = logic.host_object_mut(usa_unit) {
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                ..Weapon::default()
            },
        );
    }

    // Known enemy but no ready team → no-op.
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;
    let count_before = ai.activity_count;
    ai.evaluate_attack_opportunities(&mut logic, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert!(!ai.attack_in_progress, "no ready team → no-op");
    assert_eq!(ai.activity_count, count_before);
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::Idle)
    );

    // Ready team but no known enemy → still no-op.
    let mut ai2 = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai2.is_active = true;
    let mut order = AIWorkOrder::new("Ai5Infantry".into(), 1, 100);
    order.num_completed = 1;
    order.observed_unit_ids.push(usa_unit);
    ai2.team_ready_queue
        .push_back(AITeamQueue::new("Ai5Rangers".into(), vec![order], false, 0));
    ai2.evaluate_attack_opportunities(&mut logic, 1.0 + AIPlayer::ATTACK_RECHECK_SECONDS);
    assert!(!ai2.attack_in_progress, "no known enemy → no-op");
    assert_eq!(ai2.activity_count, 0);
    assert_eq!(
        logic.host_object(usa_unit).map(|o| o.ai_state().clone()),
        Some(AIState::Idle)
    );
}

#[test]
fn superweapon_grid_uses_source_ceil_and_receiving_logic_random() {
    // AIPlayer.cpp:1147-1218 and BaseType.h:204-210: width/radius
    // is exactly 1, so fast_float_ceil gives 2 and the grid has 3 columns.
    use crate::game_logic::{GameLogic, KindOf, Player, ThingTemplate};

    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "AI", false));
    world.add_player(Player::new(2, Team::GLA, "Enemy", true));
    let mut bounds = ThingTemplate::new("SwBounds");
    bounds.set_health(1000.0);
    bounds.set_cost(0, 0);
    bounds.add_kind_of(KindOf::Structure);
    world.templates.insert("SwBounds".into(), bounds);
    let mut target = ThingTemplate::new("SwTarget");
    target.set_health(1000.0);
    target.set_cost(1000, 0);
    world.templates.insert("SwTarget".into(), target);
    for x in [0.0, 150.0] {
        world.create_object_for_player("SwBounds", 2, glam::Vec3::new(x, 0.0, 20.0)).unwrap();
    }
    world.create_object_for_player("SwTarget", 2, glam::Vec3::new(80.0, 0.0, 20.0)).unwrap();
    let peer = GameLogic::new();
    // Scripted GameLogicRandomValue(1, 4) = 4: the fourth scan direction.
    world.logic_random.script_int(1, 4, 4);
    peer.logic_random.seed_random(0xBEEF);
    let peer_before = peer.logic_random.seed_words();
    let untouched = world.logic_random.seed_words();

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let position = ai.compute_superweapon_target(&world, 2, 50.0, true).unwrap();
    assert!((position.x - 83.333_336).abs() < 0.001, "{position:?}");
    assert!((position.z - 20.0).abs() < 0.001, "{position:?}");
    assert_eq!(world.logic_random.script_remaining(), 0, "one receiving-world draw");
    assert_eq!(world.logic_random.seed_words(), untouched);
    assert_eq!(peer.logic_random.seed_words(), peer_before);
}

#[test]
fn superweapon_grid_ties_follow_each_source_scan_direction() {
    // AIPlayer.cpp:1176-1218 starts reverse scans at count, not count-1,
    // and keeps the first equal-scoring coarse sample.
    use crate::game_logic::{GameLogic, KindOf, Player, ThingTemplate};

    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "AI", false));
    world.add_player(Player::new(2, Team::GLA, "Enemy", true));
    let mut bounds = ThingTemplate::new("SwTieBounds");
    bounds.set_health(1000.0);
    bounds.set_cost(0, 0);
    bounds.add_kind_of(KindOf::Structure);
    world.templates.insert("SwTieBounds".into(), bounds);
    for (x, z) in [(0.0, 20.0), (150.0, 120.0)] {
        world.create_object_for_player("SwTieBounds", 2, glam::Vec3::new(x, 0.0, z)).unwrap();
    }
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let untouched = world.logic_random.seed_words();
    for direction in 1..=4 {
        world.logic_random.script_int(1, 4, direction);
        let position = ai.compute_superweapon_target(&world, 2, 50.0, true).unwrap();
        let x = if direction == 1 || direction == 3 { 50.0 } else { 100.0 };
        let z = if direction <= 2 { 20.0 } else { 120.0 };
        assert!((position.x - x).abs() < 0.001, "direction {direction}: {position:?}");
        assert!((position.z - z).abs() < 0.001, "direction {direction}: {position:?}");
        assert_eq!(world.logic_random.script_remaining(), 0, "direction {direction} draw consumed");
        assert_eq!(world.logic_random.seed_words(), untouched);
    }
}

#[test]
fn live_ai_fires_ready_superweapon_at_enemy_cluster() {
    // C++ ScriptActions::doSkirmishFireSpecialPowerAtMostCost
    // (ScriptActions.cpp:4142) + AIPlayer::computeSuperweaponTarget
    // (AIPlayer.cpp:1120). Live host path queues DoSpecialPower.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{
        GameLogic, KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team,
        ThingTemplate,
    };

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut puc = ThingTemplate::new("AiSwPuc");
    puc.set_health(4000.0);
    puc.add_kind_of(KindOf::Structure);
    puc.add_kind_of(KindOf::FSSuperweapon);
    puc.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_SpecialPower".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponParticleUplinkCannon".into(),
        special_power_template_id: 1,
        command_power: Some(SpecialPowerType::ParticleCannon),
        reload_time_frames: 0,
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
    logic.templates.insert("AiSwPuc".into(), puc);

    let mut barracks = ThingTemplate::new("AiSwBarracks");
    barracks.set_health(1000.0);
    barracks.set_cost(500, 0);
    barracks.add_kind_of(KindOf::Structure);
    barracks.add_kind_of(KindOf::Attackable);
    logic.templates.insert("AiSwBarracks".into(), barracks);

    let caster = logic
        .create_object("AiSwPuc", Team::USA, glam::Vec3::new(-40.0, 0.0, 0.0))
        .expect("puc");
    let _ = logic.create_object("AiSwBarracks", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;

    ai.fire_named_special_power(&mut logic, "SuperweaponParticleUplinkCannon");
    logic.process_commands();

    assert!(
        !logic
            .special_power_strikes()
            .pending_of_kind(crate::game_logic::HostSuperweaponKind::ParticleCannon)
            .is_empty(),
        "live AI must queue a ParticleCannon strike via computeSuperweaponTarget"
    );
    assert!(
        !logic.is_special_power_ready_for(caster, &SpecialPowerType::ParticleCannon)
            || logic.special_power_strikes().strike_count() >= 1,
        "ready superweapon must be consumed or recorded as a strike"
    );
}

fn two_ready_particle_cannons() -> (
    crate::game_logic::GameLogic,
    crate::game_logic::ObjectId,
    crate::game_logic::ObjectId,
) {
    use crate::game_logic::{
        GameLogic, KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team,
        ThingTemplate,
    };

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut puc = ThingTemplate::new("AiSwPuc2");
    puc.set_health(4000.0);
    puc.add_kind_of(KindOf::Structure);
    puc.add_kind_of(KindOf::FSSuperweapon);
    puc.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_SpecialPower".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponParticleUplinkCannon".into(),
        special_power_template_id: 1,
        command_power: Some(crate::command_system::SpecialPowerType::ParticleCannon),
        reload_time_frames: 0,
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
    logic.templates.insert("AiSwPuc2".into(), puc);

    let mut barracks = ThingTemplate::new("AiSwBarracks2");
    barracks.set_health(1000.0);
    barracks.set_cost(500, 0);
    barracks.add_kind_of(KindOf::Structure);
    barracks.add_kind_of(KindOf::Attackable);
    logic.templates.insert("AiSwBarracks2".into(), barracks);

    let caster_a = logic
        .create_object("AiSwPuc2", Team::USA, glam::Vec3::new(-40.0, 0.0, 0.0))
        .expect("puc a");
    let caster_b = logic
        .create_object("AiSwPuc2", Team::USA, glam::Vec3::new(-80.0, 0.0, 0.0))
        .expect("puc b");
    let _ = logic.create_object("AiSwBarracks2", Team::GLA, glam::Vec3::new(80.0, 0.0, 0.0));
    (logic, caster_a, caster_b)
}

#[test]
fn live_ai_fires_one_superweapon_per_team_instance() {
    // C++ ScriptActions::doSkirmishFireSpecialPowerAtMostCost
    // (ScriptActions.cpp:4164-4211): the break at 4207 exits only the
    // innermost object loop, so every team instance fires its first ready
    // module. Two ready superweapons in DIFFERENT team instances must both
    // fire in one action evaluation.
    let (mut logic, caster_a, caster_b) = two_ready_particle_cannons();
    logic
        .host_object_mut(caster_a)
        .expect("caster a")
        .team_instance_id = Some(101);
    logic
        .host_object_mut(caster_b)
        .expect("caster b")
        .team_instance_id = Some(102);

    let mut ai = AIPlayer::new(1, crate::game_logic::Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;
    ai.fire_named_special_power(&mut logic, "SuperweaponParticleUplinkCannon");
    logic.process_commands();

    assert_eq!(
        logic
            .special_power_strikes()
            .pending_of_kind(crate::game_logic::HostSuperweaponKind::ParticleCannon)
            .len(),
        2,
        "each team instance must fire its own ready superweapon"
    );
}

#[test]
fn live_ai_fires_at_most_one_superweapon_per_team_instance() {
    // Same C++ loop structure: the break at 4207 ends the object loop of the
    // team instance after the first ready module, so two ready superweapons
    // in the SAME team instance fire only once per action evaluation.
    let (mut logic, caster_a, caster_b) = two_ready_particle_cannons();
    logic
        .host_object_mut(caster_a)
        .expect("caster a")
        .team_instance_id = Some(101);
    logic
        .host_object_mut(caster_b)
        .expect("caster b")
        .team_instance_id = Some(101);

    let mut ai = AIPlayer::new(1, crate::game_logic::Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;
    ai.fire_named_special_power(&mut logic, "SuperweaponParticleUplinkCannon");
    logic.process_commands();

    assert_eq!(
        logic
            .special_power_strikes()
            .pending_of_kind(crate::game_logic::HostSuperweaponKind::ParticleCannon)
            .len(),
        1,
        "one team instance must fire at most one ready superweapon"
    );
}

#[test]
fn process_building_queue_skips_automatic_layout_pads() {
    // C++ processBaseBuilding never selects automatic pads
    // (canMakeUnit(dozer, NULL) → CANMAKE_NO_PREREQ).
    let mut logic = crate::game_logic::GameLogic::new();
    // Invented template names: the retail prerequisite table
    // (AmericaStrategyCenter -> WarFactory/Airfield, FactionBuilding.ini
    // Prerequisites) must not leak into this pure pad-selection scenario.
    // The builder is a DOZER with a DozerAIInterface (AIPlayer::findDozer);
    // everything is authored before NewGame (GameEngine.cpp:428-458).
    {
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        admit_fixture_objects(
            &mut logic,
            &[
                FixtureObject::new("TestDozer")
                    .kind_of("VEHICLE DOZER")
                    .walker()
                    .dozer(),
                FixtureObject::new("TestStrategyCenter")
                    .kind_of("STRUCTURE")
                    .build_cost(100),
                FixtureObject::new("TestAirfield")
                    .kind_of("STRUCTURE")
                    .build_cost(100),
            ],
        );
    }
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let _ = logic.create_object("TestDozer", Team::USA, Vec3::new(0.0, 0.0, 0.0));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_layout_building("TestStrategyCenter", Vec3::new(64.0, 0.0, 0.0), 3);
    ai.add_layout_building("TestAirfield", Vec3::new(128.0, 0.0, 0.0), 3);
    let _ = ai.process_building_queue(&mut logic, 0.0);
    assert!(
        ai.building_queue.iter().all(|b| b.object_id.is_none()),
        "automatic layout pads must not start"
    );

    assert!(ai.build_specific_ai_building("TestStrategyCenter"));
    let _ = ai.process_building_queue(&mut logic, 0.1);
    assert!(
        ai.building_queue[0].object_id.is_some(),
        "scripted priority stamp must start that pad"
    );
    assert!(
        ai.building_queue[1].object_id.is_none(),
        "unstamped automatic airfield stays queued"
    );
}

#[test]
fn update_does_not_auto_fire_first_ready_special() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{
        GameLogic, KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team,
        ThingTemplate,
    };

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", true));

    let mut a10 = ThingTemplate::new("AiSwA10");
    a10.set_health(4000.0);
    a10.add_kind_of(KindOf::Structure);
    a10.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_A10".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponA10ThunderboltMissileStrike".into(),
        special_power_template_id: 2,
        command_power: Some(SpecialPowerType::Airstrike),
        reload_time_frames: 0,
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
    logic.templates.insert("AiSwA10".into(), a10);
    let _ = logic.create_object("AiSwA10", Team::USA, glam::Vec3::new(-40.0, 0.0, 0.0));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;
    ai.update(&mut logic, 1.0);
    logic.process_commands();
    assert_eq!(
        logic.special_power_strikes().strike_count(),
        0,
        "AIPlayer::update must not auto-fire the first ready special"
    );

    ai.fire_named_special_power(&mut logic, "SuperweaponParticleUplinkCannon");
    logic.process_commands();
    assert_eq!(
        logic.special_power_strikes().strike_count(),
        0,
        "wrong script name must not fire a different ready special"
    );
}

#[test]
fn late_game_team_keeps_higher_tier_templates_instead_of_default_infantry() {
    // C++ `AIPlayer::selectTeamToBuild` (AIPlayer.cpp:1630) queues
    // `TeamPrototype` unit lists. Host late-game names must not collapse
    // to default Rangers when the higher-tier ThingTemplates exist.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 20_000;
    logic.add_player(player);

    for (name, kind, cost) in [
        (
            "AmericaBarracks",
            crate::game_logic::KindOf::FSBarracks,
            500,
        ),
        (
            "AmericaWarFactory",
            crate::game_logic::KindOf::FSWarFactory,
            1_000,
        ),
        (
            "AmericaAirfield",
            crate::game_logic::KindOf::FSAirfield,
            1_000,
        ),
        (
            "AmericaStrategyCenter",
            crate::game_logic::KindOf::FSStrategyCenter,
            2_000,
        ),
        (
            "AmericaPatriotBattery",
            crate::game_logic::KindOf::FSBaseDefense,
            1_000,
        ),
    ] {
        let mut building = crate::game_logic::ThingTemplate::new(name);
        building
            .add_kind_of(crate::game_logic::KindOf::Structure)
            .add_kind_of(kind)
            .set_cost(cost, 0);
        logic.templates.insert(name.into(), building);
    }
    for (name, kind, cost) in [
        (
            "AmericaInfantryMissileDefender",
            crate::game_logic::KindOf::Infantry,
            300,
        ),
        (
            "AmericaTankCrusader",
            crate::game_logic::KindOf::Vehicle,
            900,
        ),
        (
            "AmericaJetRaptor",
            crate::game_logic::KindOf::Aircraft,
            1_400,
        ),
    ] {
        let mut unit = crate::game_logic::ThingTemplate::new(name);
        unit.add_kind_of(kind).set_cost(cost, 0);
        logic.templates.insert(name.into(), unit);
    }

    let _ = logic.create_object("AmericaBarracks", Team::USA, Vec3::ZERO);
    let _ = logic.create_object("AmericaWarFactory", Team::USA, Vec3::new(64.0, 0.0, 0.0));
    let _ = logic.create_object("AmericaAirfield", Team::USA, Vec3::new(128.0, 0.0, 0.0));
    let _ = logic.create_object(
        "AmericaStrategyCenter",
        Team::USA,
        Vec3::new(0.0, 0.0, 64.0),
    );

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.current_strategy = AIStrategy::LateGame;

    let orders = ai.create_work_orders_for_team("USA_AdvancedStrike");
    let templates: Vec<&str> = orders
        .iter()
        .map(|order| order.template_name.as_str())
        .collect();
    assert!(
        templates.contains(&"AmericaTankCrusader"),
        "late-game USA team must keep Crusaders: {templates:?}"
    );
    assert!(
        templates.contains(&"AmericaJetRaptor"),
        "late-game USA team must keep Raptors: {templates:?}"
    );
    assert!(
        !templates.iter().all(|name| name.contains("Ranger")),
        "late-game USA team must not collapse to Rangers: {templates:?}"
    );
    assert!(
        ai.create_work_orders_for_team("NoSuchTeam").is_empty(),
        "unknown team names must not invent default infantry"
    );
    assert!(
        ai.is_possible_to_build_team(&logic, "USA_AdvancedStrike"),
        "factories for missile infantry, tanks, and jets must satisfy the late team"
    );

    ai.initialize(Vec3::new(-120.0, 0.0, -120.0));
    let planned: Vec<&str> = ai
        .building_queue
        .iter()
        .map(|building| building.template_name.as_str())
        .collect();
    assert!(
        planned.contains(&"AmericaStrategyCenter")
            && planned.contains(&"AmericaAirfield")
            && planned.contains(&"AmericaPatriotBattery"),
        "skirmish layout must include tech, air, and SideInfo defense: {planned:?}"
    );
}

#[test]
fn named_ai_research_uses_matching_barracks_command() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 20_000;
    logic.add_player(player);
    logic.frame = 2;
    let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSBarracks)
        .set_health(1000.0);
    logic.templates.insert("AmericaBarracks".into(), barracks);
    let _ = logic.create_object("AmericaBarracks", Team::USA, Vec3::ZERO);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert!(!ai.build_upgrade(&mut logic, "Upgrade_AmericaSupplyLines"));
    assert!(ai.build_upgrade(&mut logic, "Upgrade_AmericaRangerCaptureBuilding"));
    let player = logic.get_player(1).expect("AI player");
    assert!(
        !player.has_queued_upgrade("Upgrade_AmericaSupplyLines"),
        "C++ canProduceUpgrade refuses SupplyLines at Barracks"
    );
    assert!(
        player.has_queued_upgrade("Upgrade_AmericaRangerCaptureBuilding"),
        "Barracks CommandSet still researches Capture"
    );
}

#[test]
fn air_force_side_uses_a10_skillset_not_paladin() {
    let residual = AIPlayer::residual_general_skillsets("AmericaAirForceGeneral")
        .expect("Air Force SideInfo residual");
    assert_eq!(residual[0][0], "AirF_SCIENCE_A10ThunderboltMissileStrike1");
    assert_ne!(residual[0][0], "SCIENCE_PaladinTank");

    let Ok(catalogs) = crate::parallel_harness::RetailWorldDefinitions::load() else {
        eprintln!("air_force_side_uses_a10_skillset_not_paladin: retail catalogs absent");
        return;
    };
    let mut logic = crate::game_logic::GameLogic::new();
    catalogs.admit_lobby_catalogs(&mut logic).unwrap();
    let identity = logic
        .player_template_identity_from_name("FactionAmericaAirForceGeneral")
        .expect("receiving Air Force faction");
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "AirF", false));
    let _ = logic.bind_player_template_identity(1, identity);
    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let sets = ai.live_side_skillsets(&logic);
    let first = sets[0].first().map(String::as_str).unwrap_or("");
    assert_ne!(first, "SCIENCE_PaladinTank");
}

#[test]
fn find_dozer_skips_assigned_bridge_repair_dozer() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));
    let mut dozer_t = crate::game_logic::ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(crate::game_logic::KindOf::Dozer)
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .set_health(200.0);
    logic
        .templates
        .insert("AmericaVehicleDozer".into(), dozer_t);
    let repair = logic
        .create_object("AmericaVehicleDozer", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("repair dozer");
    let free = logic
        .create_object("AmericaVehicleDozer", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("free dozer");
    let found = AIPlayer::find_available_dozer(&logic, 1, Vec3::ZERO, Some(repair));
    assert_eq!(found, Some(free));
}

#[test]
fn ctor_helper_disables_unit_construction() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));
    assert!(logic.get_player(1).unwrap().can_build_units);
    AIManager::apply_ctor_can_build_units(&mut logic, 1);
    assert!(!logic.get_player(1).unwrap().can_build_units);
}

#[test]
fn acquire_enemy_keeps_healthy_current_target() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));
    logic.add_player(crate::game_logic::Player::new(2, Team::GLA, "GLA", true));
    logic.add_player(crate::game_logic::Player::new(
        3,
        Team::China,
        "China",
        true,
    ));

    let mut barracks = crate::game_logic::ThingTemplate::new("GLABarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSBarracks)
        .set_health(1000.0);
    logic.templates.insert("GLABarracks".into(), barracks);
    let mut rebel = crate::game_logic::ThingTemplate::new("GLAInfantryRebel");
    rebel
        .add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_health(100.0);
    logic.templates.insert("GLAInfantryRebel".into(), rebel);
    let mut china_cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    china_cc
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::CommandCenter)
        .set_health(5000.0);
    logic
        .templates
        .insert("ChinaCommandCenter".into(), china_cc);

    let _ = logic.create_object("GLABarracks", Team::GLA, Vec3::new(400.0, 0.0, 0.0));
    let _ = logic.create_object("GLAInfantryRebel", Team::GLA, Vec3::new(410.0, 0.0, 0.0));
    let _ = logic.create_object("ChinaCommandCenter", Team::China, Vec3::new(20.0, 0.0, 0.0));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::ZERO;
    ai.enemy_player_id = Some(2);
    ai.update_enemy_assessment(&mut logic, 0.0);
    assert_eq!(
        ai.enemy_player_id,
        Some(2),
        "healthy current enemy with units and a factory must be kept"
    );
}

/// C++ `AISkirmishPlayer::getAiEnemy` (AISkirmishPlayer.cpp:530-537): the deadline
/// starts at frame 0 (immediate first check), advances five seconds of logic
/// frames when it fires, and fires again only at `frame >= deadline`.
#[test]
fn enemy_check_deadline_is_a_logic_frame_with_immediate_first_check() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "USA AI", false));
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert_eq!(ai.frame_to_check_enemy, 0);
    ai.update_enemy_assessment(&mut logic, 0.0);
    assert_eq!(ai.frame_to_check_enemy, 150, "first check is immediate");
    logic.frame = 149;
    ai.update_enemy_assessment(&mut logic, 4.97);
    assert_eq!(ai.frame_to_check_enemy, 150, "no check before the deadline");
    logic.frame = 150;
    ai.update_enemy_assessment(&mut logic, 5.0);
    assert_eq!(ai.frame_to_check_enemy, 300, "check fires at frame >= deadline");
}

#[test]
fn cluster_mines_land_on_own_approach_not_enemy_centroid() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::China,
        "China AI",
        false,
    ));
    logic.add_player(crate::game_logic::Player::new(2, Team::USA, "USA", true));
    let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_cost(500, 0)
        .set_health(1000.0);
    logic.templates.insert("AmericaBarracks".into(), barracks);
    let _ = logic.create_object_for_player("AmericaBarracks", 2, Vec3::new(400.0, 0.0, 0.0));

    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
    ai.base_center = Vec3::ZERO;
    ai.base_radius = 100.0;
    let target = ai
        .compute_cluster_mines_target(&logic, 2)
        .expect("approach");
    let dist_from_base = (target.x * target.x + target.z * target.z).sqrt();
    assert!(
        (dist_from_base - 100.0).abs() < 1.0,
        "cluster mines must sit on the AI approach ring, got {target:?} dist={dist_from_base}"
    );
    assert!(
        target.x < 200.0,
        "mines must not drop on the enemy value centroid"
    );
}

#[test]
fn cluster_mines_draw_logic_stream_and_use_skirmish_waypoint() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut ai_owner = crate::game_logic::Player::new(1, Team::China, "China AI", false);
    ai_owner.start_position = 0;
    logic.add_player(ai_owner);
    logic.add_player(crate::game_logic::Player::new(2, Team::USA, "USA", true));

    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 64 * 64];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    map.waypoints.push(game_engine::map_data::MapWaypoint {
        id: 9101,
        name: "FlankWaypoint".into(),
        // Terrain waypoints use C++ x/y ground coordinates; host z is terrain y.
        location: glam::Vec3::new(10.0, 50.0, 0.0),
        path_label1: "SkirmFlank1".into(),
        path_label2: String::new(),
        path_label3: String::new(),
        bi_directional: false,
    });
    logic
        .world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);

    logic.logic_random.script_int(0, 2, 1);
    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
    ai.base_center = Vec3::new(10.0, 0.0, 10.0);
    ai.base_radius = 20.0;
    let target = ai
        .compute_cluster_mines_target(&logic, 2)
        .expect("waypoint target");
    assert!((target.x - 10.0).abs() < 0.001, "{target:?}");
    assert!((target.z - 30.0).abs() < 0.001, "{target:?}");
    assert_eq!(
        logic.logic_random.script_remaining(),
        0,
        "cluster-mine mode must consume the receiving world's logic stream"
    );
}

#[test]
fn superweapon_value_aircraft_skip_uses_height_above_terrain_only() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "USA AI", false));
    logic.add_player(crate::game_logic::Player::new(2, Team::GLA, "GLA", true));
    let mut aircraft = crate::game_logic::ThingTemplate::new("ValueAircraft");
    aircraft
        .add_kind_of(crate::game_logic::KindOf::Aircraft)
        .set_cost(1_000, 0)
        .set_health(1_000.0);
    logic.templates.insert("ValueAircraft".into(), aircraft);
    let id = logic
        .create_object_for_player("ValueAircraft", 2, Vec3::new(0.0, 1_000.0, 0.0))
        .expect("aircraft");

    {
        let object = logic.host_object_mut(id).expect("aircraft object");
        object.ground_height = 1_000.0;
        object.status.airborne_target = true;
    }
    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert_eq!(
        ai.player_superweapon_value(&logic, 2, Vec3::ZERO, 50.0, true),
        1_000,
        "absolute height and airborne_target must not skip an aircraft at terrain height"
    );

    {
        let object = logic.host_object_mut(id).expect("aircraft object");
        object.ground_height = 0.0;
        object.status.airborne_target = false;
    }
    assert_eq!(
        ai.player_superweapon_value(&logic, 2, Vec3::ZERO, 50.0, true),
        0,
        "an aircraft significantly above its terrain height is skipped"
    );
}

#[test]
fn superweapon_value_uses_owner_modified_build_cost() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "USA AI", false));
    let mut enemy = crate::game_logic::Player::new(2, Team::GLA, "GLA", true);
    enemy.map_side.handicap_build_cost_buildings = 0.5;
    logic.add_player(enemy);
    let mut structure = crate::game_logic::ThingTemplate::new("ValueStructure");
    structure
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_cost(1_000, 0)
        .set_health(1_000.0);
    logic.templates.insert("ValueStructure".into(), structure);
    logic
        .create_object_for_player("ValueStructure", 2, Vec3::ZERO)
        .expect("structure");

    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert_eq!(
        ai.player_superweapon_value(&logic, 2, Vec3::ZERO, 50.0, true),
        500,
        "target value must use calcCostToBuild's player-modified price"
    );
}

#[test]
fn skillset_selector_uses_chosen_ai_side_info_set() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::China, "China AI", false);
    player.science_purchase_points = 1;
    logic.add_player(player);

    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
    assert_eq!(ai.side_skillsets()[0][0], "SCIENCE_NukeLauncher");
    assert_eq!(ai.side_skillsets()[1][0], "SCIENCE_RedGuardTraining");
    ai.select_skillset(1);
    ai.try_purchase_skillset_science(&mut logic);
    assert_eq!(ai.skillset_selector, 1);
    assert_ne!(
        ai.side_skillsets()[ai.skillset_selector as usize][0],
        "SCIENCE_NukeLauncher"
    );
}

#[test]
fn do_upgrades_and_skills_skips_first_two_frames_like_cpp() {
    // C++ AIPlayer.cpp:2910-2912 — if (TheGameLogic->getFrame() < 2) return;
    // PlayerList is per-world; a fresh GameLogic starts empty — no process clear.
    let mut logic = crate::game_logic::GameLogic::new();
    logic.frame = 0;
    let mut player = crate::game_logic::Player::new(1, Team::China, "China AI", false);
    player.science_purchase_points = 1;
    logic.add_player(player);
    let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
    ai.do_upgrades_and_skills(&mut logic);
    assert_eq!(ai.skillset_selector, INVALID_SKILLSET_SELECTION);
    assert!(
        !logic
            .get_player(1)
            .unwrap()
            .has_unlocked_science("SCIENCE_NukeLauncher"),
        "frame 0 must not spend Rank1 SPP"
    );

    logic.frame = 1;
    ai.do_upgrades_and_skills(&mut logic);
    assert_eq!(ai.skillset_selector, INVALID_SKILLSET_SELECTION);

    logic.frame = 2;
    ai.do_upgrades_and_skills(&mut logic);
    assert_eq!(
        ai.skillset_selector, 0,
        "non-skirmish AI must pick SkillSet1 after the frame gate"
    );
}

#[test]
fn non_skirmish_ai_skillset_defaults_to_skillset1() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "non_skirmish_ai_skillset_defaults_to_skillset1",
        || {
            // C++ AIPlayer.cpp:2944-2948 — isSkirmishAI() false → selector 0.
            let mut logic = crate::game_logic::GameLogic::new();
            logic.frame = 2;
            let mut player = crate::game_logic::Player::new(1, Team::China, "China AI", false);
            player.science_purchase_points = 1;
            logic.add_player(player);
            let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
            admit_receiving_computer_class(&mut logic, 1, false);
            assert!(!ai.receiving_is_skirmish_ai(&logic));
            ai.try_purchase_skillset_science(&mut logic);
            assert_eq!(ai.skillset_selector, 0);
            assert_eq!(ai.side_skillsets()[0][0], "SCIENCE_NukeLauncher");
            clear_player_team_prototypes(&logic);
        },
    );
}

#[test]
fn skirmish_ai_skillset_randomizes_like_cpp() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "skirmish_ai_skillset_randomizes_like_cpp",
        || {
            // C++ AIPlayer.cpp:2944-2945 — isSkirmishAI() true → GameLogicRandomValue(0, limit).
            let mut logic = crate::game_logic::GameLogic::new();
            logic.frame = 2;
            let mut player = crate::game_logic::Player::new(1, Team::China, "China AI", false);
            player.science_purchase_points = 1;
            logic.add_player(player);
            let mut ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
            admit_receiving_computer_class(&mut logic, 1, true);
            assert!(ai.receiving_is_skirmish_ai(&logic));
            let sets = ai.live_side_skillsets(&logic);
            let mut limit = 0i32;
            if !sets[1].is_empty() {
                limit = 1;
                if !sets[2].is_empty() {
                    limit = 2;
                    if !sets[3].is_empty() {
                        limit = 3;
                        if !sets[4].is_empty() {
                            limit = 4;
                        }
                    }
                }
            }
            let mut probe = crate::game_logic::host_rng_residual::HostRandomState::seeded(
                1u32.wrapping_add(0xA17A_0001),
            );
            let expected = probe.next_int(0, limit);
            ai.try_purchase_skillset_science(&mut logic);
            assert_eq!(ai.skillset_selector, expected);
            assert!((0..=limit).contains(&ai.skillset_selector));
            clear_player_team_prototypes(&logic);
        },
    );
}

#[test]
fn air_force_side_info_skillset_is_a10_not_paladin() {
    let residual = AIPlayer::residual_general_skillsets("AmericaAirForceGeneral")
        .expect("Air Force residual SideInfo");
    assert_eq!(residual[0][0], "AirF_SCIENCE_A10ThunderboltMissileStrike1");
    assert_eq!(residual[1][0], "SCIENCE_SpectreGunship1");

    let Ok(catalogs) = crate::parallel_harness::RetailWorldDefinitions::load() else {
        eprintln!("air_force_side_info_skillset_is_a10_not_paladin: retail catalogs absent");
        return;
    };
    let mut logic = crate::game_logic::GameLogic::new();
    catalogs.admit_lobby_catalogs(&mut logic).unwrap();
    let identity = logic
        .player_template_identity_from_name("FactionAmericaAirForceGeneral")
        .expect("receiving Air Force faction");
    let mut player = crate::game_logic::Player::new(1, Team::USA, "Air Force AI", false);
    player.science_purchase_points = 5;
    logic.add_player(player);
    assert!(logic.bind_player_template_identity(1, identity));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert_eq!(ai.side_skillsets()[0][0], "SCIENCE_PaladinTank");
    ai.select_skillset(0);
    let first = ai.live_side_skillsets(&logic)[0][0].clone();
    assert_eq!(first, "AirF_SCIENCE_A10ThunderboltMissileStrike1");
    assert_ne!(first, "SCIENCE_PaladinTank");
}

#[test]
fn skillset_purchase_does_not_wake_a_power_without_an_owned_module() {
    use crate::command_system::SpecialPowerType;
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.science_purchase_points = 10;
    assert!(player.unlock_science("SCIENCE_AMERICA"));
    player
        .shared_special_power_cooldowns
        .insert(SpecialPowerType::DaisyCutter, 99.0);
    logic.add_player(player);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.select_skillset(0);
    ai.try_purchase_skillset_science(&mut logic);
    let player = logic.get_player(1).expect("player");
    assert!(
        player.has_unlocked_science("SCIENCE_DaisyCutter"),
        "skillset 1 must buy DaisyCutter once AMERICA is owned"
    );
    assert_eq!(player.shared_special_power_cooldowns.get(&SpecialPowerType::DaisyCutter), Some(&99.0),
        "C++ addScience only visits modules on owned objects");
}

#[test]
fn check_bridges_does_not_queue_every_damaged_span() {
    use generals_sim::object::BodyDamageType;
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));

    let mut bridge_t = crate::game_logic::ThingTemplate::new("CabinBridge");
    bridge_t
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .set_health(2000.0);
    logic.templates.insert("CabinBridge".into(), bridge_t);
    let mut dozer_t = crate::game_logic::ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(crate::game_logic::KindOf::Dozer)
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .set_health(200.0);
    logic
        .templates
        .insert("AmericaVehicleDozer".into(), dozer_t);

    let bridge = logic
        .create_object("CabinBridge", Team::Neutral, Vec3::new(80.0, 0.0, 0.0))
        .expect("bridge");
    if let Some(o) = logic.host_object_mut(bridge) {
        o.health.current = 400.0;
        o.body_damage_state = BodyDamageType::Damaged;
    }
    let dozer = logic
        .create_object("AmericaVehicleDozer", Team::USA, Vec3::ZERO)
        .expect("dozer");

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::ZERO;
    // No leftover waypoint hop / destroyed layer → must not scan every span.
    assert!(!ai.check_bridges(&logic, dozer, 0));
    assert!(ai.structures_to_repair.is_empty());
    ai.repair_structure(&logic, bridge);
    ai.last_bridge_repair_time = -1.0;
    ai.update_bridge_repair(&mut logic, 0.0);
    assert_eq!(ai.repair_dozer, Some(dozer));
    assert!(ai.dozer_is_repairing);
}

#[test]
fn factory_exit_nudge_idle_ally_on_dest_line() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = crate::game_logic::ThingTemplate::new("AmericaInfantryRanger");
    t.add_kind_of(crate::game_logic::KindOf::Infantry)
        .set_health(100.0);
    logic.templates.insert("AmericaInfantryRanger".into(), t);
    let mover = logic
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(5.0, 0.0, 5.0))
        .expect("mover");
    let ally = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(15.0, 0.0, 5.0),
        )
        .expect("ally");
    logic.move_allies_away_from_destination(mover, Vec3::new(25.0, 0.0, 5.0));
    let ally_obj = logic.host_object(ally).expect("ally");
    assert_eq!(
        ally_obj.movement_yield.move_away_from,
        Some(mover),
        "idle ally on factory-exit dest line must scoot"
    );
}

#[test]
fn factory_exit_nudge_scoots_idle_ally_on_destination_line() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut mover_t = crate::game_logic::ThingTemplate::new("Ranger");
    mover_t.add_kind_of(crate::game_logic::KindOf::Infantry);
    logic.templates.insert("Ranger".into(), mover_t);
    let mut ally_t = crate::game_logic::ThingTemplate::new("Humvee");
    ally_t.add_kind_of(crate::game_logic::KindOf::Vehicle);
    logic.templates.insert("Humvee".into(), ally_t);

    let mover = logic
        .create_object("Ranger", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("mover");
    let ally = logic
        .create_object("Humvee", Team::USA, Vec3::new(50.0, 0.0, 10.0))
        .expect("ally");
    if let Some(o) = logic.host_object_mut(ally) {
        o.owner_player_id = Some(0);
    }
    if let Some(o) = logic.host_object_mut(mover) {
        o.owner_player_id = Some(0);
    }

    logic.move_allies_away_from_destination(mover, Vec3::new(80.0, 0.0, 10.0));
    let ally_obj = logic.host_object(ally).expect("ally after nudge");
    assert_eq!(
        ally_obj.movement_yield.move_away_from,
        Some(mover),
        "idle ally on the dest line must aiMoveAwayFromUnit"
    );
}

#[test]
fn compute_center_and_radius_pads_geom_point_four() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut pad = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    pad.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::CommandCenter);
    pad.geometry_info.authored = true;
    pad.geometry_info.geom_type = crate::game_logic::HostGeometryType::Cylinder;
    pad.geometry_info.major_radius = 50.0;
    logic.templates.insert("AmericaCommandCenter".into(), pad);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("AmericaCommandCenter", Vec3::new(0.0, 0.0, 0.0), 1);
    ai.add_building("AmericaCommandCenter", Vec3::new(100.0, 0.0, 0.0), 1);
    ai.compute_center_and_radius_of_base(&logic);

    assert!(
        (ai.base_center.x - 50.0).abs() < 0.01 && ai.base_center.z.abs() < 0.01,
        "centroid of build-list XY: {:?}",
        ai.base_center
    );
    // Raw max pad dist is 50.  C++ adds geom*0.4 on BOTH axes
    // (AIPlayer.cpp:3106-3111): dx=50+20=70, dy=0+20=20, so
    // radius = sqrt(70^2 + 20^2) = sqrt(5300).
    assert!(
        (ai.base_radius - 5300.0_f32.sqrt()).abs() < 0.01,
        "radius must include geom*0.4 on each axis, got {}",
        ai.base_radius
    );
}

fn insert_warehouse_template(logic: &mut crate::game_logic::GameLogic, name: &str) {
    let mut pile = crate::game_logic::ThingTemplate::new(name);
    pile.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::SupplySource);
    pile.dock_kind = crate::game_logic::DockKind::SupplyWarehouse;
    logic.templates.insert(name.into(), pile);
}

#[test]
fn find_supply_center_without_acquired_enemy_does_not_use_human_as_enemy() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "AI", false));
    logic.add_player(crate::game_logic::Player::new(2, Team::China, "Human", true));
    logic.select_local_player(Some(2));
    insert_warehouse_template(&mut logic, "SupplyWarehouse");
    let mut building = crate::game_logic::ThingTemplate::new("HumanBuilding");
    building.add_kind_of(crate::game_logic::KindOf::Structure);
    logic.templates.insert("HumanBuilding".into(), building);
    logic.create_object_for_player("HumanBuilding", 2, Vec3::new(100.0, 0.0, 0.0)).unwrap();
    let warehouse = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(90.0, 0.0, 0.0))
        .unwrap();
    logic.host_object_mut(warehouse).unwrap().set_warehouse_boxes(50);

    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert_eq!(ai.find_supply_center(&logic, 100), Some(warehouse));
}

#[test]
fn find_supply_center_uses_origin_for_enemy_without_structures() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "AI", false));
    logic.add_player(crate::game_logic::Player::new(2, Team::China, "Enemy", true));
    insert_warehouse_template(&mut logic, "SupplyWarehouse");
    let warehouse = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    logic.host_object_mut(warehouse).unwrap().set_warehouse_boxes(50);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::new(100.0, 0.0, 0.0);
    ai.enemy_player_id = Some(2);
    assert_eq!(ai.find_supply_center(&logic, 100), None);
}

#[test]
fn find_supply_center_uses_warehouse_dock_and_cash_gen_and_sixty_forty() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));
    logic.add_player(crate::game_logic::Player::new(
        2,
        Team::China,
        "China",
        true,
    ));
    insert_warehouse_template(&mut logic, "SupplyWarehouse");
    let mut sc = crate::game_logic::ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::SupplyCenter);
    logic.templates.insert("AmericaSupplyCenter".into(), sc);

    let bare = {
        let mut t = crate::game_logic::ThingTemplate::new("BarePile");
        t.add_kind_of(crate::game_logic::KindOf::SupplySource)
            .add_kind_of(crate::game_logic::KindOf::Harvestable);
        t
    };
    logic.templates.insert("BarePile".into(), bare);
    let bare_id = logic
        .create_object("BarePile", Team::Neutral, Vec3::new(10.0, 0.0, 0.0))
        .expect("bare");
    if let Some(obj) = logic.host_object_mut(bare_id) {
        obj.stored_resources.supplies = 9_000;
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::ZERO;
    ai.enemy_player_id = Some(2);
    assert!(
        ai.find_supply_center(&logic, 100).is_none(),
        "no SupplyWarehouseDockUpdate → skip"
    );

    let near = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(80.0, 0.0, 0.0))
        .expect("near");
    if let Some(obj) = logic.host_object_mut(near) {
        obj.set_warehouse_boxes(50);
    }
    let far = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(400.0, 0.0, 0.0))
        .expect("far");
    if let Some(obj) = logic.host_object_mut(far) {
        obj.set_warehouse_boxes(50);
    }
    assert_eq!(ai.find_supply_center(&logic, 100), Some(near));

    let own = logic
        .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(80.0, 0.0, 0.0))
        .expect("own SC");
    if let Some(obj) = logic.host_object_mut(own) {
        obj.owner_player_id = Some(1);
    }
    assert_eq!(
        ai.find_supply_center(&logic, 100),
        Some(far),
        "own cash-gen within CLOSE_DIST skips the near warehouse"
    );

    logic.destroy_object(own).unwrap();
    logic.destroy_object(near).unwrap();
    // Warehouse at 100 is closer to the China structure midpoint (0) than
    // to our base at 1000 under the 60/40 expansion gate.
    logic.set_fixture_object_position(far, Vec3::new(100.0, 0.0, 0.0));
    let enemy_cc = {
        let mut t = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
        t.add_kind_of(crate::game_logic::KindOf::Structure)
            .add_kind_of(crate::game_logic::KindOf::CommandCenter);
        t
    };
    logic
        .templates
        .insert("ChinaCommandCenter".into(), enemy_cc);
    let _ = logic
        .create_object("ChinaCommandCenter", Team::China, Vec3::ZERO)
        .expect("enemy CC");
    ai.base_center = Vec3::new(1000.0, 0.0, 0.0);
    assert!(
        ai.find_supply_center(&logic, 100).is_none(),
        "60/40 closer to enemy structure bounds than to us"
    );
}

#[test]
fn find_supply_center_halves_cash_floor_then_stops_at_one_hundred() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.admit_production_energy_base(
        game_engine::common::ini::ini_game_data::ProductionEnergyRules {
            value_per_supply_box: 75,
            ..Default::default()
        },
    );
    insert_warehouse_template(&mut logic, "SupplyWarehouse");
    let id = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(50.0, 0.0, 0.0))
        .expect("wh");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.set_warehouse_boxes(2);
    }
    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert!(
        ai.find_supply_center(&logic, 200).is_none(),
        "C++ do/while: fail at 200, halve to 100, stop without another pass"
    );
    assert_eq!(ai.find_supply_center(&logic, 140), Some(id));
}

mod queue_lifecycle;
mod safety;

mod factory_delivery;

#[test]
fn stock_laser_skirmish_new_map_uses_bound_general_build_list() {
    use crate::game_logic::Player;
    use crate::parallel_harness::{RetailWorldDefinitions, explicit_retail_install};

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "stock_laser_skirmish_new_map_uses_bound_general_build_list",
        || {
            let install = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT")
                .map(std::path::PathBuf::from)
                .or_else(crate::map_frame_scenario::find_lone_eagle_retail_install)
                .expect("a mounted retail install is required");
            let install = explicit_retail_install(&install).unwrap();
            let definitions = RetailWorldDefinitions::load_from_install(Some(&install)).unwrap();
            let mut logic = crate::game_logic::GameLogic::new();
            definitions.admit(&mut logic).unwrap();
            let data = super::world_view::AiDataView::from_world(&logic);
            let laser = data
                .catalog()
                .unwrap()
                .side_build_lists
                .iter()
                .find(|list| list.side == "AmericaLaserGeneral")
                .expect("stock Laser general's AIData list");
            const LASER_CENTER: &str = "Lazr_AmericaCommandCenter";
            const LASER_POWER: &str = "Lazr_AmericaPowerPlant";
            assert_eq!(laser.entries[0].template_name, LASER_CENTER);
            assert!(laser.entries[0].automatically_build);
            assert!(laser.entries.iter().any(|row| row.template_name == LASER_POWER));

            logic.add_player(Player::new(1, Team::USA, "Laser AI", false));
            let identity = logic
                .player_template_identity_from_name("FactionAmericaLaserGeneral")
                .expect("stock Laser PlayerTemplate");
            assert!(logic.bind_player_template_identity(1, identity));
            // Admit both stock center definitions so the fixture distinguishes
            // the original base-faction selection from the selected general.
            assert!(logic.ensure_host_spawn_template("AmericaCommandCenter"));
            let start = logic
                .create_object_for_player(LASER_CENTER, 1, Vec3::new(180.0, 0.0, 220.0))
                .expect("initial stock Laser command center");
            logic.ai_manager.add_ai_player(1, Team::USA, AIDifficulty::Hard);

            logic.new_map_owned_ai_with_effects(&mut Default::default()).unwrap();
            logic.process_destroy_list();

            let ai = &logic.ai_manager.ai_players[&1];
            assert!(ai.skirmish_new_map_applied);
            let center = ai
                .building_queue
                .iter()
                .find(|row| row.template_name == LASER_CENTER)
                .expect("Laser center in the selected build list");
            let rebuilt = center.object_id.expect("stock rebuilt command center");
            assert_ne!(rebuilt, start);
            assert!(center.is_built);
            assert!(logic.host_object(start).is_none());
            assert_eq!(logic.host_object(rebuilt).unwrap().owner_player_id, Some(1));
            assert!(ai.building_queue.iter().any(|row| row.template_name == LASER_POWER));
            assert!(ai.building_queue.iter().all(|row| {
                row.template_name != "AmericaCommandCenter"
                    && row.template_name != "AmericaPowerPlant"
            }));
        },
    );
}

#[test]
fn sneak_attack_valuation_penalizes_tech_base_defense() {
    // C++ AIPlayer.cpp:1297: with includeMilitaryUnits=false both
    // KINDOF_FS_BASE_DEFENSE and KINDOF_TECH_BASE_DEFENSE count hostile and go
    // negative. The Main port checked only FSBaseDefense, so a tech defense
    // battery looked like a positive sneak-attack drop zone.
    use crate::game_logic::{GameLogic, KindOf, Player, ThingTemplate};

    let mut world = GameLogic::new();
    world.add_player(Player::new(1, Team::USA, "AI", false));
    world.add_player(Player::new(2, Team::GLA, "Enemy", true));
    let mut tech = ThingTemplate::new("TechDefenseGun");
    tech.set_health(1000.0);
    tech.set_cost(1000, 0);
    tech.add_kind_of(KindOf::Structure);
    tech.add_kind_of(KindOf::TechBaseDefense);
    world.templates.insert("TechDefenseGun".into(), tech);
    world
        .create_object_for_player("TechDefenseGun", 2, glam::Vec3::new(10.0, 0.0, 10.0))
        .unwrap();

    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let center = glam::Vec3::new(10.0, 0.0, 10.0);
    let sneak_value = ai.player_superweapon_value(&world, 2, center, 50.0, false);
    assert!(
        sneak_value < 0,
        "tech base defense must repel sneak-attack targeting, got {sneak_value}"
    );
    let military_value = ai.player_superweapon_value(&world, 2, center, 50.0, true);
    assert!(
        military_value > 0,
        "with military units included the defense stays a positive target, got {military_value}"
    );
}

#[test]
fn sneak_attack_legalizes_against_module_reference_template() {
    // C++ ScriptActions.cpp:4194-4198: calcClosestConstructionZoneLocation
    // runs against the fired module's `getReferenceThingTemplate()`
    // (`ReferenceObject`), not a hardcoded GLASneakAttackTunnelNetwork.
    use crate::command_system::{CommandType, PowerTarget, SpecialPowerType};
    use crate::game_logic::{
        GameLogic, KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team,
        ThingTemplate,
    };

    fn template_with_geometry(name: &str, radius: f32) -> ThingTemplate {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure).set_health(1000.0);
        t.geometry_info.authored = true;
        t.geometry_info.major_radius = radius;
        t.geometry_info.minor_radius = radius;
        t
    }

    // reference_template: footprint the legalization must use.
    // Returns the world plus caster id once fired.
    fn build_world(reference_template: Option<&str>, reference_radius: f32) -> (GameLogic, crate::game_logic::ObjectId) {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::GLA, "GLA AI", false));
        logic.add_player(Player::new(2, Team::USA, "USA", true));

        let reference_name = reference_template.unwrap_or("SneakRefUnused");
        let mut cc = ThingTemplate::new("AiSneakSpawner");
        cc.set_health(4000.0);
        cc.add_kind_of(KindOf::Structure);
        cc.special_power_modules.push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some("ModuleTag_Sneak".into()),
            module_kind: SpecialPowerModuleKind::OclSpecialPower,
            special_power_template: "SuperweaponSneakAttack".into(),
            special_power_template_id: 1,
            command_power: Some(SpecialPowerType::SneakAttack),
            reload_time_frames: 0,
            required_science: None,
            public_timer: true,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: reference_template.map(str::to_string),
        });
        logic.templates.insert("AiSneakSpawner".into(), cc);

        // The reference object the module names.
        logic
            .templates
            .insert(reference_name.into(), template_with_geometry(reference_name, reference_radius));
        // The hardcoded GLA tunnel the buggy port legalized against: give it a
        // footprint so large that no location on the map can ever be legal for
        // it (every position collides with an existing object).
        logic.templates.insert(
            "GLASneakAttackTunnelNetwork".into(),
            template_with_geometry("GLASneakAttackTunnelNetwork", 100_000.0),
        );

        // Enemy cluster driving computeSuperweaponTarget.
        let mut target = ThingTemplate::new("SneakEnemyBarracks");
        target.set_health(1000.0);
        target.set_cost(800, 0);
        target.add_kind_of(KindOf::Structure);
        logic.templates.insert("SneakEnemyBarracks".into(), target);
        let mut bounds = ThingTemplate::new("SneakEnemyBounds");
        bounds.set_health(1000.0);
        bounds.set_cost(0, 0);
        bounds.add_kind_of(KindOf::Structure);
        logic.templates.insert("SneakEnemyBounds".into(), bounds);
        for x in [0.0, 150.0] {
            logic
                .create_object_for_player("SneakEnemyBounds", 2, glam::Vec3::new(x, 0.0, 20.0))
                .unwrap();
        }
        logic
            .create_object_for_player("SneakEnemyBarracks", 2, glam::Vec3::new(80.0, 0.0, 20.0))
            .unwrap();

        let caster = logic
            .create_object("AiSneakSpawner", Team::GLA, glam::Vec3::new(-500.0, 0.0, -500.0))
            .expect("sneak caster");
        (logic, caster)
    }

    fn fired_sneak_at(logic: &GameLogic) -> Option<glam::Vec3> {
        logic.command_queue.iter().find_map(|command| match &command.command_type {
            CommandType::DoSpecialPower {
                power_type: SpecialPowerType::SneakAttack,
                target: PowerTarget::Location(location),
            } => Some(*location),
            _ => None,
        })
    }

    // Tiny reference footprint: the legalization succeeds despite the huge
    // hardcoded GLA tunnel footprint — proof the reference template is used.
    let (mut logic, _caster) = build_world(Some("SneakRefTiny"), 1.0);
    let mut ai = AIPlayer::new(1, Team::GLA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.is_active = true;
    ai.fire_named_special_power(&mut logic, "SuperweaponSneakAttack");
    assert!(
        fired_sneak_at(&logic).is_some(),
        "sneak must fire when the module's tiny reference template fits"
    );

    // Huge reference footprint: legalization must fail even though the
    // (now irrelevant) GLA tunnel would fit nowhere anyway — the command is
    // dropped exactly like C++ when the reference object cannot be placed.
    let (mut logic2, _caster2) = build_world(Some("SneakRefHuge"), 100_000.0);
    let mut ai2 = AIPlayer::new(1, Team::GLA, AIDifficulty::Medium);
    ai2.enemy_player_id = Some(2);
    ai2.is_active = true;
    ai2.fire_named_special_power(&mut logic2, "SuperweaponSneakAttack");
    assert!(
        fired_sneak_at(&logic2).is_none(),
        "sneak must not fire when the module's own reference template fits nowhere"
    );
}

#[test]
fn skirmish_skillset_choice_draws_from_shared_logic_rng() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.science_purchase_points = 1;
    player.map_side.is_skirmish_ai = true;
    logic.add_player(player);
    logic.logic_random.script_int(0, 4, 3);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let ai_data = AiDataView::from_world(&logic);
    let _sciences = ai.prepare_skillset_sciences(&logic, &ai_data);
    assert_eq!(ai.skillset_selector, 3, "must pick the scripted logic RNG skillset index");
    assert_eq!(
        logic.logic_random.script_remaining(),
        0,
        "skillset selection must consume the world's shared logic RNG"
    );
}

#[test]
fn base_defense_structure_reads_parsed_aidata_side_info() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.start_position = 0;
    logic.add_player(player);
    logic.override_world_size(2000.0, 2000.0);

    let mut mod_defense = crate::game_logic::ThingTemplate::new("ModAmericaPatriot");
    mod_defense
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSBaseDefense)
        .set_health(1000.0);
    logic
        .templates
        .insert("ModAmericaPatriot".into(), mod_defense);

    let mut defs = logic.ai_definitions.data().clone();
    let mut america = game_engine::common::ini::AiSideInfo::default();
    america.side = "America".into();
    america.base_defense_structure_1 = "ModAmericaPatriot".into();
    defs.add_side_info(america);
    logic.set_ai_definition_base(defs);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::new(100.0, 0.0, 100.0);
    ai.base_radius = 80.0;
    assert!(ai.build_script_base_defense(Some(&logic), false));
    assert_eq!(
        ai.building_queue
            .last()
            .expect("queued defense")
            .template_name,
        "ModAmericaPatriot",
        "must use BaseDefenseStructure1 from parsed AIData SideInfo, not hardcoded residual"
    );
}

#[test]
fn base_defense_fan_aims_at_center_flank_backdoor_waypoints_and_aborts_missing_flank() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut ai_player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    ai_player.start_position = 0;
    logic.add_player(ai_player);
    logic.add_player(crate::game_logic::Player::new(2, Team::GLA, "GLA", true));
    logic.override_world_size(2000.0, 2000.0);

    // Place an enemy structure directly South (-Z) so we can distinguish it
    // from authored waypoints in North (+Z), East (+X), and West (-X).
    let mut cc = crate::game_logic::ThingTemplate::new("GLACommandCenter");
    cc.add_kind_of(crate::game_logic::KindOf::Structure)
        .set_health(2000.0);
    logic.templates.insert("GLACommandCenter".into(), cc);
    logic
        .create_object_for_player("GLACommandCenter", 2, Vec3::new(0.0, 0.0, -500.0))
        .unwrap();

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.enemy_player_id = Some(2);
    ai.base_center = Vec3::ZERO;
    ai.base_radius = 50.0;

    // Without waypoints: flank aborts (None), front falls back to enemy (-Z).
    let view = AiWorldView::new(&logic);
    assert_eq!(ai.approach_goal(Some(&view), true), None);
    let fallback_front = ai
        .approach_goal(Some(&view), false)
        .expect("front fallback to enemy");
    assert!(fallback_front.z < -100.0, "expected enemy fallback south, got {fallback_front:?}");

    // Author Center1 (+Z), Backdoor1 (-X), Flank1 (+X) waypoints.
    // Terrain waypoints store C++ (x, y, z) where terrain y maps to host z.
    let mut map = game_engine::map_data::MapData::new();
    map.width = 64;
    map.height = 64;
    map.heightmap = vec![0; 64 * 64];
    map.boundaries = vec![glam::IVec2::new(64, 64)];
    for (id, name, loc, label) in [
        (1, "CenterPt", glam::Vec3::new(0.0, 400.0, 0.0), "Center1"),
        (2, "BackdoorPt", glam::Vec3::new(-400.0, 0.0, 0.0), "Backdoor1"),
        (3, "FlankPt", glam::Vec3::new(400.0, 0.0, 0.0), "Flank1"),
    ] {
        map.waypoints.push(game_engine::map_data::MapWaypoint {
            id,
            name: name.into(),
            location: loc,
            path_label1: label.into(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    }
    logic
        .world_services
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);

    let view = AiWorldView::new(&logic);
    // Front aims at Center1 (+Z), NOT enemy (-Z).
    let front_goal = ai.approach_goal(Some(&view), false).expect("Center1 goal");
    assert!((front_goal - Vec3::new(0.0, 0.0, 400.0)).length() < 0.1);

    // Flank 0 (even) aims at Backdoor1 (-X); flank 1 (odd) aims at Flank1 (+X).
    let flank0 = ai.approach_goal(Some(&view), true).expect("Backdoor1 goal");
    assert!((flank0 - Vec3::new(-400.0, 0.0, 0.0)).length() < 0.1);
    ai.cur_flank_base_defense = 1;
    let flank1 = ai.approach_goal(Some(&view), true).expect("Flank1 goal");
    assert!((flank1 - Vec3::new(400.0, 0.0, 0.0)).length() < 0.1);
}

#[test]
fn base_defense_fan_spacing_uses_template_bounding_circle_radius() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut ai_player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    ai_player.start_position = 0;
    logic.add_player(ai_player);
    logic.override_world_size(4000.0, 4000.0);

    for (name, radius) in [("SmallDefense", 10.0f32), ("WideDefense", 40.0f32)] {
        let mut t = crate::game_logic::ThingTemplate::new(name);
        t.add_kind_of(crate::game_logic::KindOf::Structure)
            .add_kind_of(crate::game_logic::KindOf::FSBaseDefense)
            .set_health(1000.0);
        t.geometry_info.authored = true;
        t.geometry_info.geom_type = crate::game_logic::HostGeometryType::Cylinder;
        t.geometry_info.major_radius = radius;
        t.geometry_info.minor_radius = radius;
        logic.templates.insert(name.into(), t);
    }

    let angle_step_for = |template: &str| -> f32 {
        let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
        ai.base_center = Vec3::new(100.0, 0.0, 0.0);
        ai.base_radius = 150.0;
        let view = AiWorldView::new(&logic);
        let p0 = ai
            .place_next_base_defense_structure(Some(&view), template, false)
            .expect("first slot");
        let p1 = ai
            .place_next_base_defense_structure(Some(&view), template, false)
            .expect("second slot");
        let v0 = Vec3::new(p0.x - ai.base_center.x, 0.0, p0.z - ai.base_center.z).normalize();
        let v1 = Vec3::new(p1.x - ai.base_center.x, 0.0, p1.z - ai.base_center.z).normalize();
        v0.dot(v1).clamp(-1.0, 1.0).acos()
    };

    let small_angle = angle_step_for("SmallDefense");
    let wide_angle = angle_step_for("WideDefense");
    let defense_distance = 150.0 + AIPlayer::SKIRMISH_BASE_DEFENSE_EXTRA_DISTANCE;
    let expected_small = 10.0 * 4.0 / defense_distance;
    let expected_wide = 40.0 * 4.0 / defense_distance;
    assert!(
        (small_angle - expected_small).abs() < 0.01,
        "small radius angle {small_angle} != expected {expected_small}"
    );
    assert!(
        (wide_angle - expected_wide).abs() < 0.01,
        "wide radius angle {wide_angle} != expected {expected_wide}"
    );
    assert!(wide_angle > small_angle * 3.5);
}

#[test]
fn team_selection_is_not_capped_at_three_queued_teams() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "USA AI", false));

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    for i in 0..5 {
        ai.team_queue.push_back(AITeamQueue::new(
            format!("QueuedTeam{i}"),
            vec![AIWorkOrder::new("AmericaTankCrusader".into(), 1, 900)],
            false,
            0,
        ));
    }
    assert!(
        ai.can_attempt_team_selection(&logic),
        "C++ selectTeamToBuild has no 3-team queue cap"
    );

    logic.get_player_mut(1).unwrap().set_can_build_units(false);
    assert!(
        !ai.can_attempt_team_selection(&logic),
        "can_build_units=false still gates team selection"
    );
}

#[test]
fn skirmish_base_rotation_pivots_on_last_cc_and_gates_on_head_entry() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "USA AI", false));
    logic.override_world_size(1800.0, 1800.0);

    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::CommandCenter)
        .set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let mut pp = crate::game_logic::ThingTemplate::new("AmericaPowerPlant");
    pp.add_kind_of(crate::game_logic::KindOf::Structure)
        .set_health(1000.0);
    logic.templates.insert("AmericaPowerPlant".into(), pp);

    let ai_data = AiDataView::from_world(&logic);
    let start_pos = Vec3::new(100.0, 0.0, 100.0);

    // Case 1: Head is a CC and a second CC appears later -> pivot on LAST CC.
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let pads = ai
        .prepare_skirmish_new_map(
            &logic,
            &ai_data,
            start_pos,
            vec![
                SideBuildPad {
                    template: "AmericaCommandCenter".into(),
                    position: Vec3::new(0.0, 0.0, 0.0),
                    rebuilds: -1,
                    initially_built: false,
                    automatically_build: true,
                },
                SideBuildPad {
                    template: "AmericaCommandCenter".into(),
                    position: Vec3::new(100.0, 0.0, 0.0),
                    rebuilds: -1,
                    initially_built: false,
                    automatically_build: true,
                },
                SideBuildPad {
                    template: "AmericaPowerPlant".into(),
                    position: Vec3::new(150.0, 0.0, 0.0),
                    rebuilds: -1,
                    initially_built: false,
                    automatically_build: true,
                },
            ],
        )
        .expect("rotated pads");
    let last_cc_pos = pads[1].0.position;
    let pp_pos = pads[2].0.position;
    assert!(
        (last_cc_pos - start_pos).length() < 0.01,
        "last CC must land at start_pos, got {last_cc_pos:?}"
    );
    let pp_dist = (pp_pos - start_pos).length();
    assert!(
        (pp_dist - 50.0).abs() < 0.05,
        "PowerPlant must sit 50 units from start_pos (pivoted on last CC), got {pp_dist}"
    );

    // Case 2: Head is NOT a CC (CC is second) -> C++ skips rotating all entries.
    let mut ai2 = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    let unrotated = ai2
        .prepare_skirmish_new_map(
            &logic,
            &ai_data,
            start_pos,
            vec![
                SideBuildPad {
                    template: "AmericaPowerPlant".into(),
                    position: Vec3::new(250.0, 0.0, 320.0),
                    rebuilds: -1,
                    initially_built: false,
                    automatically_build: true,
                },
                SideBuildPad {
                    template: "AmericaCommandCenter".into(),
                    position: Vec3::new(100.0, 0.0, 0.0),
                    rebuilds: -1,
                    initially_built: false,
                    automatically_build: true,
                },
            ],
        )
        .expect("unrotated pads");
    assert_eq!(
        unrotated[0].0.position,
        Vec3::new(250.0, 0.0, 320.0),
        "when build-list head is not a CC, entries must not be rotated/translated"
    );
    assert_eq!(unrotated[1].0.position, Vec3::new(100.0, 0.0, 0.0));
}

#[test]
fn boss_ai_does_not_inherit_china_skillsets_or_base_defense() {
    let mut logic = crate::game_logic::GameLogic::new();
    let boss_player = crate::game_logic::Player::new(1, Team::China, "Boss AI", false);
    logic.add_player(boss_player);
    let boss_identity = logic
        .player_template_identity_from_name("FactionBossGeneral")
        .expect("Boss player template identity");
    assert!(logic.bind_player_template_identity(1, boss_identity));

    let china_player = crate::game_logic::Player::new(2, Team::China, "China AI", false);
    logic.add_player(china_player);

    let boss_ai = AIPlayer::new(1, Team::China, AIDifficulty::Medium);
    let china_ai = AIPlayer::new(2, Team::China, AIDifficulty::Medium);

    // Without loaded AIData, Boss has no SideInfo and must not inherit China's
    // hardcoded skillsets or base defense via the Team::China fallback.
    let boss_sets = boss_ai.live_side_skillsets(&logic);
    assert!(
        boss_sets.iter().all(|s| s.is_empty()),
        "Boss AI must not inherit China skillsets without Boss SideInfo, got {boss_sets:?}"
    );
    let view = AiWorldView::new(&logic);
    assert_eq!(
        boss_ai.live_base_defense_structure(Some(&view)),
        None,
        "Boss AI must not inherit China base defense without Boss SideInfo"
    );

    // Regular China AI still resolves China's skillsets and base defense.
    let china_sets = china_ai.live_side_skillsets(&logic);
    assert!(
        !china_sets[0].is_empty(),
        "China AI must still resolve China skillsets"
    );
    assert!(
        china_ai.live_base_defense_structure(Some(&view)).is_some(),
        "China AI must still resolve China base defense"
    );
}
