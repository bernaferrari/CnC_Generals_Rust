//! AI team selection, timers, unit cost estimates, and readiness checks.

use super::*;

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
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut humvee = crate::game_logic::ThingTemplate::new("AmericaVehicleHumvee");
    humvee.set_cost(700, 0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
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
fn selecting_a_team_reinforce_does_not_arm_timer() {
    // C++ selectTeamToReinforce success returns before m_teamTimer is written.
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 50_000;
    logic.add_player(player);
    let mut tank = crate::game_logic::ThingTemplate::new("AmericaTankCrusader");
    tank.add_kind_of(crate::game_logic::KindOf::Vehicle)
        .set_cost(100, 0);
    logic.definitions.templates.insert("AmericaTankCrusader".into(), tank);
    let mut wf = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
    wf.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSWarFactory);
    logic.definitions.templates.insert("AmericaWarFactory".into(), wf);

    let tank_id = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::ZERO)
        .expect("live crusader");
    if let Some(obj) = logic.host_object_mut(tank_id) {
        obj.owner_player_id = Some(1);
        obj.identity.team_instance_name = "HQ_Timer_TankTeam".into();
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
    ai.military_turn(&mut logic, 43.0);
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
        .definitions.templates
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
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSBarracks)
        .set_cost(500, 0);
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);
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
    ai.in_match(&mut logic, |world, player, _| {
        assert!(world.build_owned_specific_ai_team(player, "HQ_SplitTeam", false, None));
    });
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
fn selecting_a_team_splits_min_max_not_max_as_required() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "selecting_a_team_splits_min_max_not_max_as_required",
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
                .definitions.templates
                .insert("AmericaInfantryRanger".into(), ranger);
            let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
            barracks
                .add_kind_of(crate::game_logic::KindOf::Structure)
                .add_kind_of(crate::game_logic::KindOf::FSBarracks)
                .set_cost(500, 0);
            logic.definitions.templates.insert("AmericaBarracks".into(), barracks);
            let _ = logic.create_object("AmericaBarracks", Team::USA, Vec3::ZERO);

            install_player_team_prototype(
                &mut logic,
                1,
                "HQ_MinMaxTeam",
                &[(1, 4, "AmericaInfantryRanger")],
                20,
            );
            let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
            ai.military_turn(&mut logic, 0.0);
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
                .definitions.templates
                .insert("AmericaInfantryRanger".into(), ranger);
            let mut barracks = crate::game_logic::ThingTemplate::new("AmericaBarracks");
            barracks
                .add_kind_of(crate::game_logic::KindOf::Structure)
                .add_kind_of(crate::game_logic::KindOf::FSBarracks)
                .set_cost(500, 0);
            logic.definitions.templates.insert("AmericaBarracks".into(), barracks);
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
                ai.is_a_good_idea_with_condition(&logic, "HQ_Auf59_ReadyOk", &AiDataView::from_world(&logic), true, |_| {}),
                "ready-queue copy must not veto a second maxInstances>1 start"
            );

            ai.team_queue.push_back(AITeamQueue::new(
                "HQ_Auf59_ReadyOk".into(),
                vec![AIWorkOrder::new("AmericaInfantryRanger".into(), 1, 20)],
                false,
                0,
            ));
            assert!(
                !ai.is_a_good_idea_with_condition(&logic, "HQ_Auf59_ReadyOk", &AiDataView::from_world(&logic), true, |_| {}),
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
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut humvee = crate::game_logic::ThingTemplate::new("AmericaVehicleHumvee");
    humvee.set_cost(700, 0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let mut barracks_t = crate::game_logic::ThingTemplate::new("AmericaBarracks");
    barracks_t.set_cost(500, 0);
    barracks_t.add_kind_of(crate::game_logic::KindOf::Structure);
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks_t);
    let mut wf_t = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
    wf_t.set_cost(1000, 0);
    wf_t.add_kind_of(crate::game_logic::KindOf::Structure);
    logic.definitions.templates.insert("AmericaWarFactory".into(), wf_t);

    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA", true);
    player.resources.supplies = 10_000;
    logic.add_player(player);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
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
        if let Some(b) = o.work.building_data.as_mut() {
            b.production_queue.clear();
        }
    }
    if let Some(o) = logic.host_object_mut(wf_id) {
        if let Some(b) = o.work.building_data.as_mut() {
            b.production_queue.clear();
        }
    }
    assert!(ai.team_factories_ready(&logic, "USA_BasicForce"));
    assert!(ai.is_possible_to_build_team(&logic, "USA_BasicForce"));

    // Busy both factories → not ready (requireIdleFactory residual).
    if let Some(o) = logic.host_object_mut(barracks_id) {
        if let Some(b) = o.work.building_data.as_mut() {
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
        if let Some(b) = o.work.building_data.as_mut() {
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

    // Idle one factory → ready again.
    if let Some(o) = logic.host_object_mut(barracks_id) {
        if let Some(b) = o.work.building_data.as_mut() {
            b.production_queue.clear();
        }
    }
    assert!(ai.team_factories_ready(&logic, "USA_BasicForce"));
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
        .definitions.templates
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
    let frame = logic.timing.frame;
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
    install_ready_roster(&mut logic, 1, &mut team);
    ai.team_ready_queue.push_back(team);
    logic.behavior.ai_manager.ai_players.insert(1, ai);
    logic.check_owned_ai_ready_teams(1);
    let ai = &logic.behavior.ai_manager.ai_players[&1];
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
        .definitions.templates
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
    let frame = logic.timing.frame;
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
    install_ready_roster(&mut logic, 1, &mut team);
    ai.team_ready_queue.push_back(team);
    logic.behavior.ai_manager.ai_players.insert(1, ai);
    logic.check_owned_ai_ready_teams(1);
    let ai = &logic.behavior.ai_manager.ai_players[&1];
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
    logic.definitions.templates.insert("AmericaTankCrusader".into(), tank);
    let mut wf = crate::game_logic::ThingTemplate::new("AmericaWarFactory");
    wf.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::FSWarFactory);
    logic.definitions.templates.insert("AmericaWarFactory".into(), wf);

    let tank_id = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::ZERO)
        .expect("live crusader");
    if let Some(obj) = logic.host_object_mut(tank_id) {
        obj.owner_player_id = Some(1);
        obj.identity.team_instance_name = "HQ_V3_TankTeam".into();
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
                .map(|o| o.identity.team_instance_name.as_str()),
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
        logic.definitions.templates.insert(name.into(), building);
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
        logic.definitions.templates.insert(name.into(), unit);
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
