use super::*;

#[test]
fn dozer_repair_sets_actively_constructing_and_completes() {
    use crate::game_logic::host_enum_table_residual::{
        actively_constructing_model_bit, host_model_condition_has,
    };
    use generals_sim::dozer::DozerTask;
    let mut logic = admitted_dozer_world();
    let sid = logic
        .create_object("TestBuilding", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("site");
    logic.host_object_mut(sid).unwrap().active_body_ledger.health.current = 100.0; // damaged
    let did = logic
        .create_object("TestDozer", Team::USA, glam::Vec3::new(2.0, 0.0, 0.0))
        .expect("dozer");
    assert!(logic.host_object(did).unwrap().can_repair(), "dozer must can_repair");
    logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::Repair { target_id: sid },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![did],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    logic.process_commands();
    // DozerActionDoActionState::update sets MODELCONDITION_ACTIVELY_CONSTRUCTING
    // while it heals (DozerAIUpdate.cpp DOZER_TASK_REPAIR branch).
    let mut constructing = false;
    for _ in 0..10 {
        drive_dozer_frame(&mut logic, &[did, sid]);
        let d = logic.host_object(did).unwrap();
        if d.work.dozer_tasks.action_is_running(DozerTask::Repair)
            && host_model_condition_has(d.model_condition_bits, actively_constructing_model_bit())
        {
            constructing = true;
            break;
        }
    }
    let d = logic.host_object(did).unwrap();
    assert!(
        constructing,
        "bits={:#x} bit={} current={:?}",
        d.model_condition_bits,
        actively_constructing_model_bit(),
        d.work.dozer_tasks.current,
    );
    // Full health: DozerAIUpdate::update (cpp:1585-1596) validates the active REPAIR
    // task with ActionManager::canRepairObject first, which refuses a building at
    // full health (ActionManager.cpp:409), so cancelTask clears the request and the
    // animation before the action state could post DOZER:RepairComplete.
    let max = logic.host_object(sid).unwrap().active_body_ledger.health.maximum;
    logic.host_object_mut(sid).unwrap().active_body_ledger.health.current = max;
    drive_dozer_frame(&mut logic, &[did, sid]);
    assert!(
        logic.observations.construction.repair_complete_events == 0,
        "the validation cancel precedes the action state's full-health branch"
    );
    assert_eq!(logic.host_object(did).unwrap().work.dozer_tasks.current, DozerTask::Invalid);
    let d = logic.host_object(did).expect("d");
    assert_eq!(d.work.dozer_tasks.requests[1].target, None);
    assert!(!host_model_condition_has(
        d.model_condition_bits,
        actively_constructing_model_bit()
    ));
}

#[test]
fn resume_construction_dispatches_only_to_the_local_dozer_in_this_match() {
    use crate::command_system::{CommandType, GameCommand, ModifierKeys};

    let setup = || {
        let mut game = admitted_dozer_world();
        let site = game.create_object("TestBuilding", Team::USA, glam::Vec3::ZERO).unwrap();
        game.host_object_mut(site).unwrap().set_status_under_construction(true);
        let builder = game.create_object("TestDozer", Team::USA, glam::Vec3::X * 12.).unwrap();
        (game, site, builder)
    };
    let (mut game, site, builder) = setup();
    let (peer, other_site, other_builder) = setup();
    assert_eq!((site, builder), (other_site, other_builder));
    let order = |game: &mut GameLogic, player_id| {
        game.queue_command(GameCommand {
            command_type: CommandType::ResumeConstruction { target_id: site },
            player_id,
            command_id: 10 + player_id,
            timestamp: std::time::SystemTime::now(),
            selected_units: vec![builder],
            modifier_keys: ModifierKeys::default(),
        });
        game.process_commands();
    };
    order(&mut game, 1);
    assert_eq!(game.host_object(site).unwrap().work.construction.builder_id, None);
    order(&mut game, 0);
    assert_eq!(game.host_object(site).unwrap().work.construction.builder_id, Some(builder));
    assert_eq!(peer.host_object(site).unwrap().work.construction.builder_id, None);
}

#[test]
fn resume_construction_assigns_dozer_and_model_bits() {
    use generals_sim::dozer::DozerTask;
    use crate::game_logic::host_enum_table_residual::{
        actively_being_constructed_model_bit, actively_constructing_model_bit,
        host_model_condition_has, partially_constructed_model_bit,
    };
    let mut logic = admitted_dozer_world();
    let sid = logic
        .create_object("TestBuilding", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("site");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(true);
        o.work.construction.percent = 0.35;
        o.set_under_construction_model_conditions(false); // awaiting
    }
    let did = logic
        .create_object("TestDozer", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("dozer");
    assert_eq!(logic.resume_construction(&[did], sid).expect("result"), true);
    assert!(logic.observations.construction.resume_construction_events > 0);
    // privateResumeConstruction -> newTask(BUILD) records the request and
    // claims the site (DozerAIUpdate.cpp:1985-1986 setBuilder).
    assert_eq!(logic.host_object(did).unwrap().work.dozer_tasks.requests[0].target, Some(sid));
    assert_eq!(logic.host_object(sid).unwrap().work.construction.builder_id, Some(did));
    // DozerAIUpdate.cpp:507-511: only DoBuildAtDock animates the builder.
    for _ in 0..300 {
        // Full logic frames so the authored locomotor carries it to the dock.
        logic.update();
        if host_model_condition_has(
            logic.host_object(did).unwrap().model_condition_bits,
            actively_constructing_model_bit(),
        ) {
            break;
        }
    }
    let d = logic.host_object(did).expect("d");
    // The Dozer action machine owns the site (DozerAIUpdate.cpp:208
    // machine->setGoalObject); the AI itself only moved to the dock
    // position (:211/:487 aiMoveToPosition), so it has no goal object.
    assert_eq!(
        d.work.dozer_tasks.primary.actions[DozerTask::Build as usize].control.goal_object,
        sid.0
    );
    assert!(
        host_model_condition_has(d.model_condition_bits, actively_constructing_model_bit()),
        "state={:?} current={:?} sub={:?}",
        d.ai_state(),
        d.work.dozer_tasks.current,
        d.work.dozer_tasks.build_sub_task,
    );
    let s = logic.host_object(sid).expect("s");
    assert!(host_model_condition_has(
        s.model_condition_bits,
        partially_constructed_model_bit()
    ));
    assert!(host_model_condition_has(
        s.model_condition_bits,
        actively_being_constructed_model_bit()
    ));
    // Second dozer cannot resume while first is actively building.
    let did2 = logic
        .create_object("TestDozer", Team::USA, glam::Vec3::new(12.0, 0.0, 0.0))
        .expect("dozer2");
    assert!(!logic.can_resume_construction_of(did2, sid));
    assert_eq!(logic.resume_construction(&[did2], sid).expect("result"), false);
    // Completed structure rejects resume.
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
    }
    assert!(!logic.can_resume_construction_of(did, sid));
}

#[test]
fn resume_construction_leaves_an_allied_players_site_unclaimed() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut p0 = Player::new(0, Team::USA, "USA", true);
    p0.alliance_team = 7;
    let mut p1 = Player::new(1, Team::USA, "Other USA", false);
    p1.alliance_team = 7;
    logic.add_player(p0);
    logic.add_player(p1);
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure).set_health(500.0);
    logic.definitions.templates.insert("AmericaPowerPlant".into(), st);
    let mut dozer_t = ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Dozer)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleDozer".into(), dozer_t);

    let sid = logic
        .create_object_for_player("AmericaPowerPlant", 1, glam::Vec3::ZERO)
        .expect("pp");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(true);
        o.work.construction.percent = 0.2;
    }
    let did = logic
        .create_object_for_player("AmericaVehicleDozer", 0, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("dozer");
    assert!(!logic.can_resume_construction_of(did, sid));
    assert!(!logic.resume_construction(&[did], sid).unwrap());
    assert_eq!(logic.host_object(sid).unwrap().work.construction.builder_id, None);
    assert_eq!(logic.host_object(did).unwrap().work.dozer_tasks.requests[0].target, None);
}

#[test]
fn resume_construction_preserves_mixed_group_orders_and_replaces_a_dying_builder() {
    use generals_sim::dozer::DozerTask;
    let mut logic = admitted_dozer_world();
    let site = logic.create_object("TestBuilding", Team::USA, glam::Vec3::ZERO).unwrap();
    logic.host_object_mut(site).unwrap().set_status_under_construction(true);
    let mut spawn = |name, x| {
        logic.create_object(name, Team::USA, glam::Vec3::new(x, 0., 0.)).unwrap()
    };
    let old = spawn("TestDozer", 50.);
    let tank = spawn("TestDozerTank", 120.);
    let builder = spawn("TestDozer", 180.);
    assert!(logic.resume_construction(&[old], site).unwrap());
    drive_dozer_frame(&mut logic, &[old, site]);
    assert_eq!(logic.host_object(old).unwrap().work.dozer_tasks.current, DozerTask::Build);

    // A refusal must not stop the rest of a moving selection.
    let frame = logic.timing.frame;
    for id in [tank, builder] {
        logic.host_object_mut(id).unwrap().set_ai_state(
            AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(!logic.resume_construction(&[tank, builder], site).unwrap());
    for id in [tank, builder] {
        assert_eq!(logic.host_object(id).unwrap().ai_state(), AIState::Moving);
    }

    // A dying unit can still be present with a live-looking task during retirement.
    logic.host_object_mut(old).unwrap().active_body_ledger.health.current = 0.;
    assert!(logic.resume_construction(&[tank, old, builder], site).unwrap());
    assert_eq!(logic.host_object(site).unwrap().work.construction.builder_id, Some(builder));
    assert_eq!(logic.host_object(tank).unwrap().ai_state(), AIState::Moving);
    assert_eq!(logic.host_object(builder).unwrap().work.dozer_tasks.requests[0].target, Some(site));
}

#[test]
fn resume_construction_paths_distant_dozer_without_constructing_anim() {
    // C++ DozerAIUpdate.cpp:211 move; :511 anim only at dock.
    use crate::game_logic::host_enum_table_residual::{
        actively_constructing_model_bit, host_model_condition_has,
    };
    let mut logic = admitted_dozer_world();
    let sid = logic
        .create_object("TestBuilding", Team::USA, glam::Vec3::ZERO)
        .expect("site");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(true);
        o.work.construction.percent = 0.1;
        o.set_under_construction_model_conditions(false); // awaiting
    }
    let did = logic
        .create_object("TestDozer", Team::USA, glam::Vec3::new(400.0, 0.0, 0.0))
        .expect("dozer");
    assert_eq!(logic.resume_construction(&[did], sid).expect("result"), true);
    // Next update picks BUILD; the one after moves toward the picked dock.
    drive_dozer_frame(&mut logic, &[did, sid]);
    drive_dozer_frame(&mut logic, &[did, sid]);
    let d = logic.host_object(did).expect("d");
    assert_eq!(d.targeting.target, Some(sid));
    assert!(
        d.movement.target_position.is_some()
            || !d.movement.path.is_empty()
            || d.targeting.target_location.is_some(),
        "player resume must path the dozer to the scaffold"
    );
    assert!(
        !host_model_condition_has(d.model_condition_bits, actively_constructing_model_bit()),
        "ACTIVELY_CONSTRUCTING only at the dock"
    );
}

#[test]
fn resume_construction_crosses_the_scaffold_obstacle() {
    use crate::game_logic::pathfinding::GridPos;
    let from = glam::Vec3::new(10.0, 0.0, 10.0);
    let to = glam::Vec3::new(160.0, 0.0, 10.0);
    let mut logic = admitted_dozer_world();
    let sid = logic
        .create_object("TestBuilding", Team::USA, to)
        .expect("site");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(true);
        o.work.construction.percent = 0.1;
        o.set_under_construction_model_conditions(false); // awaiting
    }
    let did = logic
        .create_object("TestDozer", Team::USA, from)
        .expect("dozer");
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
            sid.0,
            None,
            None,
        );
    }
    logic.force_map_loaded_for_path_test(true);
    assert_eq!(logic.resume_construction(&[did], sid).expect("result"), true);
    // Pick, then the move state paths ignoring the scaffold it will build.
    drive_dozer_frame(&mut logic, &[did, sid]);
    drive_dozer_frame(&mut logic, &[did, sid]);
    let _ = logic.process_pathfind_queue();
    let d = logic.host_object(did).expect("d");
    assert_eq!(d.motion.blocking.ignored_obstacle_id, Some(sid));
    let xs: Vec<i32> = d
        .movement
        .path
        .iter()
        .map(|wp| logic.pathfinding_system.grid.world_to_grid(*wp).x)
        .collect();
    let crosses = xs.windows(2).any(|w| {
        let lo = w[0].min(w[1]);
        let hi = w[0].max(w[1]);
        lo <= wall_x && wall_x <= hi
    });
    assert!(
        crosses,
        "resume must ignore the scaffold and cross its obstacle, xs={xs:?} wall={wall_x}"
    );
}

#[test]
fn resume_construction_allows_dead_or_retasked_builder() {
    // C++ ActionManager.cpp:458-485 — stale exclusive builder must not freeze resume.
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure).set_health(500.0);
    logic.definitions.templates.insert("AmericaPowerPlant".into(), st);
    let mut dozer_t = ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Dozer)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleDozer".into(), dozer_t);

    let sid = logic
        .create_object("AmericaPowerPlant", Team::USA, glam::Vec3::ZERO)
        .expect("pp");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(true);
        o.work.construction.percent = 0.4;
        o.work.construction.builder_id = Some(ObjectId(9999));
    }
    let did = logic
        .create_object(
            "AmericaVehicleDozer",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("dozer");
    assert!(
        logic.can_resume_construction_of(did, sid),
        "dead builder_id must not block resume"
    );
    assert_eq!(logic.resume_construction(&[did], sid).expect("result"), true);
    assert_eq!(logic.host_object(sid).and_then(|o| o.work.construction.builder_id), Some(did));

    let did2 = logic
        .create_object(
            "AmericaVehicleDozer",
            Team::USA,
            glam::Vec3::new(14.0, 0.0, 0.0),
        )
        .expect("dozer2");
    let ai_entry_frame = logic.timing.frame;
    if let Some(d) = logic.host_object_mut(did) {
        d.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        d.targeting.target = None;
        // C++ DozerAIUpdate.cpp:2012-2022 cancelTask / internalCancelTask
        // clears the BUILD task target when the dozer is re-tasked, so
        // ActionManager.cpp:463-485 no longer sees it as actively building.
        d.set_dozer_task_build_target(None);
    }
    assert!(
        logic.can_resume_construction_of(did2, sid),
        "re-tasked builder must not block resume"
    );
    assert_eq!(logic.resume_construction(&[did2], sid).expect("result"), true);
    assert_eq!(
        logic.host_object(sid).and_then(|o| o.work.construction.builder_id),
        Some(did2)
    );
}

#[test]
fn worker_build_or_repair_releases_supply_dock() {
    // C++ WorkerAIUpdate.cpp:598-660 — newTask BUILD/REPAIR exits supply-truck.
    use crate::game_logic::{KindOf, SupplyTruckState, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut worker_t = ThingTemplate::new("GLAInfantryWorker");
    worker_t
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Harvester)
        .set_health(100.0);
    logic.definitions.templates.insert("GLAInfantryWorker".into(), worker_t);
    let mut dock_t = ThingTemplate::new("GLASupplyStash");
    dock_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplySource)
        .set_health(400.0);
    logic.definitions.templates.insert("GLASupplyStash".into(), dock_t);

    let dock_id = logic
        .create_object("GLASupplyStash", Team::GLA, glam::Vec3::ZERO)
        .expect("dock");
    let wid = logic
        .create_object(
            "GLAInfantryWorker",
            Team::GLA,
            glam::Vec3::new(8.0, 0.0, 0.0),
        )
        .expect("worker");
    if let Some(dock) = logic.host_object_mut(dock_id) {
        dock.work.docking.active_docker = Some(wid);
    }
    if let Some(w) = logic.host_object_mut(wid) {
        w.work.supply.preferred_dock_id = Some(dock_id);
        w.targeting.target = Some(dock_id);
        w.work.supply.truck_state = SupplyTruckState::DockingWarehouse;
        w.work.supply.force_pending = true;
        w.work.supply.next_dock_action_frame = 12;
    }

    logic.worker_exit_supply_for_dozer_task(wid);
    let dock = logic.host_object(dock_id).expect("dock live");
    assert_eq!(dock.work.docking.active_docker, None);
    let w = logic.host_object(wid).expect("worker live");
    assert_eq!(w.work.supply.preferred_dock_id, None);
    assert_eq!(w.work.supply.truck_state, SupplyTruckState::Idle);
    assert!(!w.work.supply.force_pending);
    assert_eq!(w.work.supply.next_dock_action_frame, 0);

    if let Some(dock) = logic.host_object_mut(dock_id) {
        dock.work.docking.active_docker = Some(wid);
    }
    if let Some(w) = logic.host_object_mut(wid) {
        w.work.supply.preferred_dock_id = Some(dock_id);
        w.work.supply.truck_state = SupplyTruckState::Wanting;
    }
    assert_eq!(logic.unit_command_begin_construct(wid, glam::Vec3::new(20.0, 0.0, 20.0)).expect("result"), true);
    assert_eq!(
        logic
            .host_object(dock_id)
            .and_then(|d| d.work.docking.active_docker),
        None
    );
    let w = logic.host_object(wid).expect("worker after construct");
    assert_eq!(w.work.supply.preferred_dock_id, None);
    assert_eq!(w.work.supply.truck_state, SupplyTruckState::Idle);
    assert_eq!(w.ai_state(), AIState::Constructing);
}

#[test]
fn cancel_construction_clears_dozer_actively_constructing() {
    use crate::game_logic::host_enum_table_residual::{
        actively_constructing_model_bit, host_model_condition_has,
    };
    let mut logic = admitted_dozer_world();
    let sid = logic
        .create_object("TestBuilding", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("site");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(true);
        o.work.construction.percent = 0.4;
        o.set_under_construction_model_conditions(false); // awaiting
    }
    let did = logic
        .create_object("TestDozer", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("dozer");
    assert_eq!(logic.resume_construction(&[did], sid).expect("result"), true);
    // DozerAIUpdate.cpp:507-511: only DoBuildAtDock animates the builder.
    for _ in 0..300 {
        // Full logic frames so the authored locomotor carries it to the dock.
        logic.update();
        if host_model_condition_has(
            logic.host_object(did).unwrap().model_condition_bits,
            actively_constructing_model_bit(),
        ) {
            break;
        }
    }
    assert!(host_model_condition_has(
        logic.host_object(did).unwrap().model_condition_bits,
        actively_constructing_model_bit()
    ));
    logic.cancel_dozers_building(sid).expect("cancel");
    // cancelTask(BUILD) -> internalTaskComplete clears the animation and request.
    let d = logic.host_object(did).expect("d");
    assert_eq!(d.ai_state(), AIState::Idle);
    assert_eq!(d.work.dozer_tasks.requests[0].target, None);
    assert!(!host_model_condition_has(
        d.model_condition_bits,
        actively_constructing_model_bit()
    ));
    assert!(logic.observations.construction.dozer_cancel_task_events > 0);
}

#[test]
fn construction_complete_clears_after_duration() {
    use crate::game_logic::host_enum_table_residual::{
        construction_complete_model_bit, host_model_condition_has,
    };
    use crate::game_logic::object::Object;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    logic.definitions.templates.insert("AmericaPowerPlant".into(), st);
    let id = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("pp");
    logic.timing.frame = 10;
    logic.notify_structure_construction_complete(id).unwrap();
    let o = logic.host_object(id).expect("o");
    assert!(host_model_condition_has(
        o.model_condition_bits,
        construction_complete_model_bit()
    ));
    // AmericaPowerPlant authors no ConstructionCompleteDuration → C++ default 0
    // flashes one frame (pose uses authored.max(1)).
    let duration = 1u32;
    assert_eq!(o.work.construction.complete_clear_frame, 10 + duration);
    // Before duration elapses: bit remains.
    let before = 10 + duration - 1;
    logic.timing.frame = before;
    if let Some(o) = logic.host_object_mut(id) {
        assert!(!o.tick_construction_complete_clear(before));
    }
    assert!(host_model_condition_has(
        logic.host_object(id).unwrap().model_condition_bits,
        construction_complete_model_bit()
    ));
    // At deadline: clear.
    let at = 10 + duration;
    logic.timing.frame = at;
    if let Some(o) = logic.host_object_mut(id) {
        assert!(o.tick_construction_complete_clear(at));
    }
    assert!(!host_model_condition_has(
        logic.host_object(id).unwrap().model_condition_bits,
        construction_complete_model_bit()
    ));
    assert_eq!(
        logic
            .host_object(id)
            .unwrap()
            .work.construction.complete_clear_frame,
        0
    );
}
