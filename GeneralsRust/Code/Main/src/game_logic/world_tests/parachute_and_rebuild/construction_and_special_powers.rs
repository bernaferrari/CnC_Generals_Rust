//! Behavior suite extracted from `parachute_and_rebuild`.
use generals_sim::scripting::events::PlayerEventKind;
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
    logic.host_object_mut(sid).unwrap().health.current = 100.0; // damaged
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
        if d.dozer_tasks.action_is_running(DozerTask::Repair)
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
        d.dozer_tasks.current,
    );
    // Full health: DozerAIUpdate::update (cpp:1585-1596) validates the active REPAIR
    // task with ActionManager::canRepairObject first, which refuses a building at
    // full health (ActionManager.cpp:409), so cancelTask clears the request and the
    // animation before the action state could post DOZER:RepairComplete.
    let max = logic.host_object(sid).unwrap().health.maximum;
    logic.host_object_mut(sid).unwrap().health.current = max;
    drive_dozer_frame(&mut logic, &[did, sid]);
    assert!(
        logic.repair_complete_events == 0,
        "the validation cancel precedes the action state's full-health branch"
    );
    assert_eq!(logic.host_object(did).unwrap().dozer_tasks.current, DozerTask::Invalid);
    let d = logic.host_object(did).expect("d");
    assert_eq!(d.dozer_tasks.requests[1].target, None);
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
    assert_eq!(game.host_object(site).unwrap().builder_id, None);
    order(&mut game, 0);
    assert_eq!(game.host_object(site).unwrap().builder_id, Some(builder));
    assert_eq!(peer.host_object(site).unwrap().builder_id, None);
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
        o.construction_percent = 0.35;
        o.set_under_construction_model_conditions(false); // awaiting
    }
    let did = logic
        .create_object("TestDozer", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("dozer");
    assert_eq!(logic.resume_construction(&[did], sid).expect("result"), true);
    assert!(logic.resume_construction_events > 0);
    // privateResumeConstruction -> newTask(BUILD) records the request and
    // claims the site (DozerAIUpdate.cpp:1985-1986 setBuilder).
    assert_eq!(logic.host_object(did).unwrap().dozer_tasks.requests[0].target, Some(sid));
    assert_eq!(logic.host_object(sid).unwrap().builder_id, Some(did));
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
        d.dozer_tasks.primary.actions[DozerTask::Build as usize].control.goal_object,
        sid.0
    );
    assert!(
        host_model_condition_has(d.model_condition_bits, actively_constructing_model_bit()),
        "state={:?} current={:?} sub={:?}",
        d.ai_state(),
        d.dozer_tasks.current,
        d.dozer_tasks.build_sub_task,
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
    logic.templates.insert("AmericaPowerPlant".into(), st);
    let mut dozer_t = ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Dozer)
        .set_health(200.0);
    logic
        .templates
        .insert("AmericaVehicleDozer".into(), dozer_t);

    let sid = logic
        .create_object_for_player("AmericaPowerPlant", 1, glam::Vec3::ZERO)
        .expect("pp");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(true);
        o.construction_percent = 0.2;
    }
    let did = logic
        .create_object_for_player("AmericaVehicleDozer", 0, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("dozer");
    assert!(!logic.can_resume_construction_of(did, sid));
    assert!(!logic.resume_construction(&[did], sid).unwrap());
    assert_eq!(logic.host_object(sid).unwrap().builder_id, None);
    assert_eq!(logic.host_object(did).unwrap().dozer_tasks.requests[0].target, None);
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
    assert_eq!(logic.host_object(old).unwrap().dozer_tasks.current, DozerTask::Build);

    // A refusal must not stop the rest of a moving selection.
    let frame = logic.frame;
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
    logic.host_object_mut(old).unwrap().health.current = 0.;
    assert!(logic.resume_construction(&[tank, old, builder], site).unwrap());
    assert_eq!(logic.host_object(site).unwrap().builder_id, Some(builder));
    assert_eq!(logic.host_object(tank).unwrap().ai_state(), AIState::Moving);
    assert_eq!(logic.host_object(builder).unwrap().dozer_tasks.requests[0].target, Some(site));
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
        o.construction_percent = 0.1;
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
    assert_eq!(d.target, Some(sid));
    assert!(
        d.movement.target_position.is_some()
            || !d.movement.path.is_empty()
            || d.target_location.is_some(),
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
        o.construction_percent = 0.1;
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
    assert_eq!(d.ignored_obstacle_id, Some(sid));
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
    logic.templates.insert("AmericaPowerPlant".into(), st);
    let mut dozer_t = ThingTemplate::new("AmericaVehicleDozer");
    dozer_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Dozer)
        .set_health(200.0);
    logic
        .templates
        .insert("AmericaVehicleDozer".into(), dozer_t);

    let sid = logic
        .create_object("AmericaPowerPlant", Team::USA, glam::Vec3::ZERO)
        .expect("pp");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(true);
        o.construction_percent = 0.4;
        o.builder_id = Some(ObjectId(9999));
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
    assert_eq!(logic.host_object(sid).and_then(|o| o.builder_id), Some(did));

    let did2 = logic
        .create_object(
            "AmericaVehicleDozer",
            Team::USA,
            glam::Vec3::new(14.0, 0.0, 0.0),
        )
        .expect("dozer2");
    let ai_entry_frame = logic.frame;
    if let Some(d) = logic.host_object_mut(did) {
        d.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        d.target = None;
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
        logic.host_object(sid).and_then(|o| o.builder_id),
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
    logic.templates.insert("GLAInfantryWorker".into(), worker_t);
    let mut dock_t = ThingTemplate::new("GLASupplyStash");
    dock_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplySource)
        .set_health(400.0);
    logic.templates.insert("GLASupplyStash".into(), dock_t);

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
        dock.dock_active_docker = Some(wid);
    }
    if let Some(w) = logic.host_object_mut(wid) {
        w.preferred_dock_id = Some(dock_id);
        w.target = Some(dock_id);
        w.supply_truck_state = SupplyTruckState::DockingWarehouse;
        w.supply_truck_force_pending = true;
        w.supply_truck_next_dock_action_frame = 12;
    }

    logic.worker_exit_supply_for_dozer_task(wid);
    let dock = logic.host_object(dock_id).expect("dock live");
    assert_eq!(dock.dock_active_docker, None);
    let w = logic.host_object(wid).expect("worker live");
    assert_eq!(w.preferred_dock_id, None);
    assert_eq!(w.supply_truck_state, SupplyTruckState::Idle);
    assert!(!w.supply_truck_force_pending);
    assert_eq!(w.supply_truck_next_dock_action_frame, 0);

    if let Some(dock) = logic.host_object_mut(dock_id) {
        dock.dock_active_docker = Some(wid);
    }
    if let Some(w) = logic.host_object_mut(wid) {
        w.preferred_dock_id = Some(dock_id);
        w.supply_truck_state = SupplyTruckState::Wanting;
    }
    assert_eq!(logic.unit_command_begin_construct(wid, glam::Vec3::new(20.0, 0.0, 20.0)).expect("result"), true);
    assert_eq!(
        logic
            .host_object(dock_id)
            .and_then(|d| d.dock_active_docker),
        None
    );
    let w = logic.host_object(wid).expect("worker after construct");
    assert_eq!(w.preferred_dock_id, None);
    assert_eq!(w.supply_truck_state, SupplyTruckState::Idle);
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
        o.construction_percent = 0.4;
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
    assert_eq!(d.dozer_tasks.requests[0].target, None);
    assert!(!host_model_condition_has(
        d.model_condition_bits,
        actively_constructing_model_bit()
    ));
    assert!(logic.dozer_cancel_task_events > 0);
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
    logic.templates.insert("AmericaPowerPlant".into(), st);
    let id = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("pp");
    logic.frame = 10;
    logic.notify_structure_construction_complete(id).unwrap();
    let o = logic.host_object(id).expect("o");
    assert!(host_model_condition_has(
        o.model_condition_bits,
        construction_complete_model_bit()
    ));
    // AmericaPowerPlant authors no ConstructionCompleteDuration → C++ default 0
    // flashes one frame (pose uses authored.max(1)).
    let duration = 1u32;
    assert_eq!(o.construction_complete_clear_frame, 10 + duration);
    // Before duration elapses: bit remains.
    let before = 10 + duration - 1;
    logic.frame = before;
    if let Some(o) = logic.host_object_mut(id) {
        assert!(!o.tick_construction_complete_clear(before));
    }
    assert!(host_model_condition_has(
        logic.host_object(id).unwrap().model_condition_bits,
        construction_complete_model_bit()
    ));
    // At deadline: clear.
    let at = 10 + duration;
    logic.frame = at;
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
            .construction_complete_clear_frame,
        0
    );
}

#[test]
fn illegal_placement_lbc_message_nonempty() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OBJECTS_IN_THE_WAY, LBC_OK, lbc_help_message,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut t = ThingTemplate::new("AmericaBarracks");
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Immobile)
        .set_health(1000.0);
    // C++ BuildAssistant.cpp:705: an immobile, overlapping footprint blocks.
    t.geometry_info.authored = true;
    t.geometry_info.geom_type = crate::game_logic::HostGeometryType::Cylinder;
    t.geometry_info.major_radius = 20.0;
    t.geometry_info.minor_radius = 20.0;
    logic.templates.insert("AmericaBarracks".into(), t);
    // Place blocking structure at origin.
    let blocker = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("blocker");
    let _ = blocker;
    let code = logic.legal_build_code_at(Team::USA, glam::Vec3::ZERO, "AmericaBarracks");
    assert_ne!(code, LBC_OK, "stacking should fail residual");
    let msg = lbc_help_message(code);
    assert!(
        !msg.is_empty(),
        "illegal LBC needs help residual, code={code}"
    );
    // objects-in-way is the expected residual class when stacking.
    if code == LBC_OBJECTS_IN_THE_WAY {
        assert!(msg.to_ascii_lowercase().contains("objects"));
    }
}

/// An enemy wreck neither forbids a building nor survives it.
#[test]
fn a_wreck_does_not_stand_in_the_way_of_a_building() {
    use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    let mut pad = crate::game_logic::ThingTemplate::new("WreckPad");
    pad.add_kind_of(KindOf::Structure).add_kind_of(KindOf::Immobile).set_health(500.0);
    logic.templates.insert("WreckPad".into(), pad);
    let mut wreck = crate::game_logic::ThingTemplate::new("LyingWreck");
    wreck.add_kind_of(KindOf::Hulk).add_kind_of(KindOf::Immobile).set_health(1.0);
    logic.templates.insert("LyingWreck".into(), wreck);
    logic.create_object("LyingWreck", Team::GLA, glam::Vec3::ZERO).expect("wreck");
    assert_eq!(logic.legal_build_code_at(Team::USA, glam::Vec3::ZERO, "WreckPad"), LBC_OK);
    assert!(logic.move_objects_for_construction_with_candidates_with_effects(
        "WreckPad", glam::Vec3::ZERO, 0., None, None, &mut Default::default(),
    ));
}

#[test]
fn structure_placement_rejects_no_clear_path() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_NO_CLEAR_PATH, LBC_OK,
    };
    use crate::game_logic::pathfinding::GridPos;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::pathfinding::PathfindCellType;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(400.0, 400.0);
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    let mut dozer_t = ThingTemplate::new("TestPathDozer");
    dozer_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Worker)
        .set_health(250.0);
    logic.templates.insert("TestPathDozer".into(), dozer_t);
    let mut bar = ThingTemplate::new("TestPathBarracks");
    bar.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("TestPathBarracks".into(), bar);

    let dozer = logic
        .create_object(
            "TestPathDozer",
            Team::USA,
            glam::Vec3::new(-100.0, 0.0, 0.0),
        )
        .expect("dozer");
    // C++ BuildAssistant.cpp:987 CLEAR_PATH → ai->isQuickPathAvailable
    // (AIUpdate.cpp:2080-2091) → Pathfinder::clientSafeQuickDoesPathExistForUI
    // (AIPathfind.cpp:8055-8103): compares TERRAIN zones only. terrain()
    // (AIPathfind.cpp:1782-1791) folds CELL_OBSTACLE into CELL_CLEAR, so
    // structure walls merge zones (applyZone ladder :2636-2666); only
    // Impassable/Water/Cliff terrain seals split them.
    let start = logic
        .pathfinding_system
        .grid
        .world_to_grid(glam::Vec3::new(-100.0, 0.0, 0.0));
    let goal = logic
        .pathfinding_system
        .grid
        .world_to_grid(glam::Vec3::new(100.0, 0.0, 0.0));
    let mid_x = (start.x + goal.x) / 2;
    // The seal must span the full grid height or the zones flow around it.
    let grid_h = logic.pathfinding_system.grid.height();
    for gy in 0..grid_h {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(mid_x, gy), PathfindCellType::Impassable);
    }
    logic.pathfinding_system.grid.rebuild_terrain_zones();
    logic.pathfinding_system.grid.rebuild_path_zones();
    let pad = glam::Vec3::new(100.0, 0.0, 0.0);
    assert_eq!(
        logic.legal_build_code_at_for_builder(Team::USA, pad, "TestPathBarracks", Some(dozer)),
        LBC_NO_CLEAR_PATH
    );
    // Without builder residual, CLEAR_PATH is not required.
    assert_eq!(
        logic.legal_build_code_at(Team::USA, pad, "TestPathBarracks"),
        LBC_OK
    );
    // Clear wall → path residual OK.
    for gy in 0..grid_h {
        logic
            .pathfinding_system
            .grid
            .set_cell_type(GridPos::new(mid_x, gy), PathfindCellType::Clear);
    }
    logic.pathfinding_system.grid.rebuild_terrain_zones();
    logic.pathfinding_system.grid.rebuild_path_zones();
    assert_eq!(
        logic.legal_build_code_at_for_builder(Team::USA, pad, "TestPathBarracks", Some(dozer)),
        LBC_OK
    );
    let without_movement_interface = logic
        .create_object(
            "TestPathBarracks",
            Team::USA,
            glam::Vec3::new(-100.0, 0.0, 80.0),
        )
        .expect("structure without a movement interface");
    assert_eq!(
        logic.legal_build_code_at_for_builder(
            Team::USA,
            pad,
            "TestPathBarracks",
            Some(without_movement_interface),
        ),
        LBC_NO_CLEAR_PATH
    );
    // C++ structure-blind parity: a full CELL_OBSTACLE wall must NOT reject —
    // terrain zones merge across it (AIPathfind.cpp:1782-1791), the ForUI gate
    // stays OK, and AIPlayer.cpp:596-602 teleports the AI dozer if walk fails.
    for gy in 0..grid_h {
        logic
            .pathfinding_system
            .grid
            .set_blocked(GridPos::new(mid_x, gy), true);
    }
    logic.pathfinding_system.grid.rebuild_terrain_zones();
    logic.pathfinding_system.grid.rebuild_path_zones();
    assert_eq!(
        logic.legal_build_code_at_for_builder(Team::USA, pad, "TestPathBarracks", Some(dozer)),
        LBC_OK
    );
}

#[test]
fn structure_placement_rejects_not_flat_enough() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_NOT_FLAT_ENOUGH, LBC_OK, footprint_height_delta,
    };
    use crate::game_logic::host_structure_economy::ALLOWED_HEIGHT_VARIATION_FOR_BUILDING;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert!((ALLOWED_HEIGHT_VARIATION_FOR_BUILDING - 10.0).abs() < 0.01);
    assert!((footprint_height_delta(&[0.0, 12.0]) - 12.0).abs() < 0.01);

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(400.0, 400.0);
    // Fog off residual so shroud does not interfere.
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    let mut t = ThingTemplate::new("TestFlatBarracks");
    t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("TestFlatBarracks".into(), t);

    // Install synthetic height cache with a steep ridge.
    let w = logic.pathfinding_system.grid.width().max(1) as u32;
    let h = logic.pathfinding_system.grid.height().max(1) as u32;
    let mut heights = vec![0.0_f32; (w * h) as usize];
    // Raise half the grid by 12 (> AllowedHeightVariation 10). Keep the step
    // below C++ WorldHeightMap::setCellCliffFlagFromHeights raw slope limit
    // (maxZ-minZ > 9.8 raw u8 samples): sentinel max 400 makes the 12-unit
    // step ~7.7 raw, so the boundary stays Clear (not Cliff) and the
    // footprint height-variation residual (NOT_FLAT) is the deciding check.
    let max_h = 400.0_f32;
    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            if x == 0 {
                heights[idx] = max_h;
            } else if x as f32 > w as f32 * 0.5 {
                heights[idx] = 12.0;
            }
        }
    }
    assert!(logic.restore_terrain_heights_from_grid(w, h, &heights));

    // Placement straddling the ridge residual should be not flat.
    let ridge = glam::Vec3::new(0.0, 0.0, 0.0);
    // Center may be flat-ish depending on grid origin; sample near world origin
    // which maps into mid-grid after override_world_size.
    let code = logic.legal_build_code_at(Team::USA, ridge, "TestFlatBarracks");
    // If samples all same side of ridge, may still be OK — force by checking
    // a point near the world x midpoint where cells change.
    let mid = glam::Vec3::new(5.0, 0.0, 0.0);
    let code_mid = logic.legal_build_code_at(Team::USA, mid, "TestFlatBarracks");
    assert!(
        code == LBC_NOT_FLAT_ENOUGH || code_mid == LBC_NOT_FLAT_ENOUGH,
        "expected not-flat residual, got {code}/{code_mid}"
    );

    // Flat far-left pad.
    let flat = glam::Vec3::new(-80.0, 0.0, 0.0);
    assert_eq!(
        logic.legal_build_code_at(Team::USA, flat, "TestFlatBarracks"),
        LBC_OK
    );
    assert!(
        logic
            .create_object_under_construction("TestFlatBarracks", Team::USA, flat)
            .is_ok()
    );
}

#[test]
fn structure_placement_checks_fine_samples_inside_the_rotated_footprint() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OK, LBC_RESTRICTED_TERRAIN,
    };
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf, Team, ThingTemplate};
    use generals_sim::pathfinding::PathfindCellType;

    let mut world = GameLogic::new();
    ensure_test_player_for_team(&mut world, Team::USA);
    world.override_world_size(400.0, 400.0);
    world.set_skirmish_rules(false, true, false, true, 1.0);
    let mut template = ThingTemplate::new("PlacementRectangle");
    template.add_kind_of(KindOf::Structure).set_health(1000.0);
    template.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 10.0,
        major_radius: 30.0,
        minor_radius: 5.0,
        authored: true,
    };
    world.templates.insert(template.name.clone(), template);

    // This cell intersects a fine sample on the long side and misses every
    // coarse sample. A quarter turn moves the rectangle clear of the cell.
    let grid = &mut world.pathfinding_system.grid;
    let cell = grid.world_to_grid(glam::Vec3::new(20.0, 0.0, -5.0));
    grid.set_cell_type(cell, PathfindCellType::Impassable);
    let check = |world: &GameLogic, angle| {
        world.legal_build_code_at_angle_for_builder_ex(
            Team::USA,
            glam::Vec3::ZERO,
            "PlacementRectangle",
            angle,
            None,
            0,
        )
    };
    assert_eq!(check(&world, 0.0), LBC_RESTRICTED_TERRAIN);
    assert_eq!(check(&world, std::f32::consts::FRAC_PI_2), LBC_OK);

    // A quarter turn alone cannot detect a mirrored rectangle. Sample a
    // point on the rotated long side that the opposite yaw leaves clear.
    let yaw = std::f32::consts::FRAC_PI_4;
    let sample = glam::Mat4::from_rotation_y(yaw)
        .transform_point3(glam::Vec3::new(20.0, 0.0, -5.0));
    let grid = &mut world.pathfinding_system.grid;
    grid.set_cell_type(cell, PathfindCellType::Clear);
    let diagonal = grid.world_to_grid(sample);
    grid.set_cell_type(diagonal, PathfindCellType::Impassable);
    assert_eq!(check(&world, yaw), LBC_RESTRICTED_TERRAIN);
    assert_eq!(check(&world, -yaw), LBC_OK);
}

#[test]
fn structure_placement_rejects_restricted_base_terrain_on_flat_walkable_ground() {
    use crate::command_executor::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType, GameCommand, ModifierKeys};
    use crate::fixture_content::{FixtureObject, admit_fixture_content_with_actions};
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OK, LBC_RESTRICTED_TERRAIN,
    };
    use crate::game_logic::script_loader::{BlendTileData, BlendTileTextureClass};
    use crate::game_logic::terrain_definitions::parse_application_terrain_sources;

    let mut world = GameLogic::new();
    admit_fixture_content_with_actions(
        &mut world,
        &[
            FixtureObject::new("TileCheckStructure")
                .kind_of("STRUCTURE IMMOBILE SELECTABLE")
                .health(1000.0)
                .field("Geometry = BOX")
                .field("GeometryMajorRadius = 10")
                .field("GeometryMinorRadius = 10"),
            FixtureObject::new("TileCheckDozer")
                .kind_of("VEHICLE DOZER SELECTABLE")
                .health(300.0)
                .field("CommandSet = TileCheckBuildSet")
                .walker()
                .dozer(),
        ],
        &[],
        "CommandButton TileCheckBuild\n Command = DOZER_CONSTRUCT\n Object = TileCheckStructure\nEnd\nCommandSet TileCheckBuildSet\n 1 = TileCheckBuild\nEnd\n",
    );
    ensure_test_player_for_team(&mut world, Team::USA);
    world.override_world_size(400.0, 400.0);
    world.set_skirmish_rules(false, true, false, true, 1.0);
    let (min, max) = world.world_bounds();
    let mut terrain = crate::game_logic::terrain::TerrainData::flat(min, max);
    let definitions = parse_application_terrain_sources(&[(
        "terrain fixture",
        "Terrain Buildable\n RestrictConstruction = No\nEnd\nTerrain Restricted\n RestrictConstruction = Yes\nEnd\n".into(),
    )]).unwrap();
    terrain.admit_construction_restrictions(
        &BlendTileData {
            tile_ndxes: vec![0, 4, 0, 7],
            blend_tile_ndxes: vec![],
            extra_blend_tile_ndxes: vec![],
            cliff_info_ndxes: vec![],
            cliff_info: vec![],
            texture_classes: ["Buildable", "Restricted"]
                .into_iter()
                .enumerate()
                .map(|(tile, name)| BlendTileTextureClass {
                    first_tile: tile as i32,
                    num_tiles: 1,
                    width: 1,
                    name: name.into(),
                })
                .collect(),
            edge_texture_classes: vec![],
            blended_tiles: vec![],
            cell_cliff_state: None,
        },
        &definitions,
    );
    let permitted = glam::Vec3::new(-80.0, 0.0, 80.0);
    let blocked = glam::Vec3::new(80.0, 0.0, 80.0);
    assert!(!terrain.restricts_construction_at(permitted.x, permitted.z));
    assert!(terrain.restricts_construction_at(blocked.x, blocked.z));
    world.terrain = Some(terrain);

    assert_eq!(
        world.legal_build_code_at(Team::USA, permitted, "TileCheckStructure"),
        LBC_OK
    );
    assert_eq!(
        world.legal_build_code_at(Team::USA, blocked, "TileCheckStructure"),
        LBC_RESTRICTED_TERRAIN,
    );
    let constructor = world
        .create_object_for_player("TileCheckDozer", 0, glam::Vec3::new(-20.0, 0.0, 0.0))
        .unwrap();
    let mut construct = |location, command_id| {
        CommandExecutor::new(&mut world, 0)
            .execute_command(GameCommand {
                command_type: CommandType::DozerConstruct {
                    template_name: "TileCheckStructure".into(),
                    location,
                    orientation: 0.0,
                },
                player_id: 0,
                command_id,
                timestamp: std::time::UNIX_EPOCH,
                selected_units: vec![constructor],
                modifier_keys: ModifierKeys::default(),
            })
            .unwrap()
    };
    assert_eq!(construct(blocked, 1), CommandResult::InvalidLocation);
    assert_eq!(construct(permitted, 2), CommandResult::Success);
}

#[test]
fn structure_placement_rejects_shrouded_location() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OK, LBC_SHROUD, cell_shroud_blocks_build,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert!(cell_shroud_blocks_build(false));
    assert!(!cell_shroud_blocks_build(true));

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(400.0, 400.0);
    logic.set_skirmish_rules(true, true, false, true, 1.0); // fog on
    let mut t = ThingTemplate::new("TestShroudBarracks");
    t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("TestShroudBarracks".into(), t);

    // Init shroud grid residual covering world.
    {
        let shroud_manager = logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.init_shroud_grid(400.0, 400.0);
        // Leave map shrouded (default Hidden) — do not reveal.
    }
    let pos = glam::Vec3::new(0.0, 0.0, 0.0);
    assert_eq!(
        logic.legal_build_code_at(Team::USA, pos, "TestShroudBarracks"),
        LBC_SHROUD
    );
    // C++ DozerAIUpdate.cpp:1648-1670 — createObject is unconditional after
    // the executor LBC gate; the shroud residual above is the placement gate.
    let scaffold = logic.create_object_under_construction("TestShroudBarracks", Team::USA, pos);
    assert!(scaffold.is_ok());
    // Remove the admitted scaffold through the normal deletion boundary:
    // otherwise the next query tests occupied ground, not revealed shroud.
    let _ = logic.destroy_object(scaffold.unwrap().unwrap());
    logic.process_destroy_list();

    // Permanent reveal → CELLSHROUD_CLEAR residual (active lookers).
    // Temporary reveal only leaves FOGGED, which still blocks build residual.
    {
        let shroud_manager = logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        let _ = shroud.reveal_map_for_player_permanently(0);
    }
    assert_eq!(
        logic.legal_build_code_at(Team::USA, pos, "TestShroudBarracks"),
        LBC_OK
    );
    assert!(
        logic
            .create_object_under_construction("TestShroudBarracks", Team::USA, pos)
            .is_ok()
    );

    // fog_of_war off → fail-open even if shrouded again.
    {
        let shroud_manager = logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        let _ = shroud.shroud_map_for_player(0);
    }
    logic.set_skirmish_rules(false, true, false, true, 1.0);
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
            "TestShroudBarracks"
        ),
        LBC_OK
    );
    // Restore this owner only; other worlds have independent shroud grids.
    {
        let shroud_manager = logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        let _ = shroud.reveal_map_for_player_permanently(0);
    }
}

#[test]
fn structure_placement_rejects_map_edge() {
    use crate::game_logic::host_production_buildable_command_residual::LBC_RESTRICTED_TERRAIN;
    use crate::game_logic::host_structure_economy::MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert!((MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD - 30.0).abs() < 0.01);

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    // Authoritative small map.
    logic.override_world_size(200.0, 200.0);
    // Shroud manager is process-global; these residuals are independent of
    // shroud, so pin fog off for deterministic parallel runs.
    logic.set_skirmish_rules(false, true, false, true, 1.0);
    let (min, max) = logic.world_bounds();
    assert!((max.x - min.x - 200.0).abs() < 0.1);

    let mut t = ThingTemplate::new("TestEdgeBarracks");
    t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("TestEdgeBarracks".into(), t);

    // 5 units from +X edge → restricted residual.
    let near_edge = glam::Vec3::new(max.x - 5.0, 0.0, 0.0);
    assert_eq!(
        logic.legal_build_code_at(Team::USA, near_edge, "TestEdgeBarracks"),
        LBC_RESTRICTED_TERRAIN
    );
    // C++ DozerAIUpdate.cpp:1648-1670 — creation itself carries no LBC gate;
    // the restricted-terrain residual above is the placement gate.
    assert!(
        logic
            .create_object_under_construction("TestEdgeBarracks", Team::USA, near_edge)
            .is_ok()
    );

    // Center of map OK.
    let center = glam::Vec3::new(0.0, 0.0, 0.0);
    assert_eq!(
        logic.legal_build_code_at(Team::USA, center, "TestEdgeBarracks"),
        crate::game_logic::host_production_buildable_command_residual::LBC_OK
    );
    assert!(
        logic
            .create_object_under_construction("TestEdgeBarracks", Team::USA, center)
            .is_ok()
    );
}

#[test]
fn supply_center_placement_rejects_too_close_to_supplies() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OK, LBC_TOO_CLOSE_TO_SUPPLIES,
    };
    use crate::game_logic::host_structure_economy::SUPPLY_BUILD_BORDER;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert!((SUPPLY_BUILD_BORDER - 20.0).abs() < 0.01);

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0); // LegalBuild edge residual room
    // This fixture isolates supply/overlap legality from its own shroud rules.
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    let mut pile = ThingTemplate::new("ArbitraryRetailSupplyIdentity");
    pile.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplySource)
        .add_kind_of(KindOf::Harvestable)
        .add_kind_of(KindOf::Resource)
        .set_health(1.0);
    logic
        .templates
        .insert("ArbitraryRetailSupplyIdentity".into(), pile);
    // Its spelling is deliberately supply-like, but without the exact C++
    // capability it must not create a CANNOT_BUILD_NEAR_SUPPLIES exclusion.
    let mut name_only = ThingTemplate::new("SupplyWarehouseNamedButNotAuthored");
    name_only.set_health(1.0);
    logic
        .templates
        .insert("SupplyWarehouseNamedButNotAuthored".into(), name_only);
    let mut sc = ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .add_kind_of(KindOf::CannotBuildNearSupplies)
        .set_health(2000.0);
    logic.templates.insert("AmericaSupplyCenter".into(), sc);
    // CC for prereq.
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let _ = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(-500.0, 0.0, 0.0),
        )
        .expect("cc");

    let _ = logic
        .create_object(
            "ArbitraryRetailSupplyIdentity",
            Team::Neutral,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("pile");
    let _ = logic
        .create_object(
            "SupplyWarehouseNamedButNotAuthored",
            Team::Neutral,
            glam::Vec3::new(500.0, 0.0, 0.0),
        )
        .expect("name-only lookalike");

    // Outside structure pad clearance (~40) but inside SupplyBuildBorder band
    // so residual returns LBC_TOO_CLOSE_TO_SUPPLIES (not OBJECTS_IN_THE_WAY).
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
            "AmericaSupplyCenter"
        ),
        LBC_TOO_CLOSE_TO_SUPPLIES
    );
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(550.0, 0.0, 0.0),
            "AmericaSupplyCenter"
        ),
        LBC_OK,
        "a Supply-looking basename without KINDOF_SUPPLY_SOURCE is not a retail exclusion source"
    );
    // Non-supply building near pile is OK for this residual (only CANNOT_BUILD_NEAR).
    let mut bar = ThingTemplate::new("TestBarracksNearPile");
    bar.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("TestBarracksNearPile".into(), bar);
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(80.0, 0.0, 0.0),
            "TestBarracksNearPile"
        ),
        LBC_OK
    );
    // C++ DozerAIUpdate.cpp:1648-1670 — creation is unconditional; the
    // too-close residual above is the placement gate.
    assert!(
        logic
            .create_object_under_construction(
                "AmericaSupplyCenter",
                Team::USA,
                glam::Vec3::new(50.0, 0.0, 0.0),
            )
            .is_ok()
    );
    // The unconditional scaffold created above is now an ordinary obstruction;
    // C++ BuildAssistant.cpp:919-941 checks overlap before supply exclusion.
    assert_ne!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(80.0, 0.0, 0.0),
            "TestBarracksNearPile"
        ),
        LBC_OK
    );
    // Far enough.
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(300.0, 0.0, 0.0),
            "AmericaSupplyCenter"
        ),
        LBC_OK
    );
    assert!(
        logic
            .create_object_under_construction(
                "AmericaSupplyCenter",
                Team::USA,
                glam::Vec3::new(300.0, 0.0, 0.0),
            )
            .is_ok()
    );
}

#[test]
fn structure_placement_rejects_objects_in_the_way() {
    use crate::game_logic::host_production_buildable_command_residual::{
        LBC_OBJECTS_IN_THE_WAY, LBC_OK,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0); // LegalBuild edge residual room
    // Shroud manager is process-global; these residuals are independent of
    // shroud, so pin fog off for deterministic parallel runs.
    logic.set_skirmish_rules(false, true, false, true, 1.0);
    // Barracks not in prereq table → fail-open prereq residual.
    let mut t = ThingTemplate::new("TestBarracksPad");
    t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("TestBarracksPad".into(), t);

    let a = logic
        .create_object_under_construction(
            "TestBarracksPad",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("first pad").expect("ObjectId");
    assert_eq!(
        logic.legal_build_code_at(Team::USA, glam::Vec3::new(0.0, 0.0, 0.0), "TestBarracksPad"),
        LBC_OBJECTS_IN_THE_WAY
    );
    // C++ DozerAIUpdate.cpp:1648-1670 — creation is unconditional; the
    // stacked-pad residual above is the placement gate.
    assert!(
        logic
            .create_object_under_construction(
                "TestBarracksPad",
                Team::USA,
                glam::Vec3::new(5.0, 0.0, 0.0),
            )
            .is_ok(),
        "stacked pad still places after the executor gate"
    );
    // Far enough.
    assert_eq!(
        logic.legal_build_code_at(
            Team::USA,
            glam::Vec3::new(200.0, 0.0, 0.0),
            "TestBarracksPad"
        ),
        LBC_OK
    );
    assert!(
        logic
            .create_object_under_construction(
                "TestBarracksPad",
                Team::USA,
                glam::Vec3::new(200.0, 0.0, 0.0),
            )
            .is_ok()
    );
    let _ = a;
}

#[test]
fn usa_puc_tech_tree_prereq_chain() {
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0); // LegalBuild edge residual room
    // Shroud manager is process-global; these residuals are independent of
    // shroud, so pin fog off for deterministic parallel runs.
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    // Seed templates residual for climb: CC free → Supply → WF → Strategy → PUC.
    for name in [
        "AmericaCommandCenter",
        "AmericaSupplyCenter",
        "AmericaWarFactory",
        "AmericaAirfield",
        "AmericaStrategyCenter",
        AMERICA_PARTICLE_CANNON_UPLINK,
    ] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure).set_health(2000.0);
        if name.contains("Particle") {
            t.add_kind_of(KindOf::FSSuperweapon);
        }
        if name.contains("Command") {
            t.add_kind_of(KindOf::CommandCenter);
        }
        logic.templates.insert(name.into(), t);
    }

    // Cannot start Supply without CC.
    assert!(
        logic
            .create_object_under_construction(
                "AmericaSupplyCenter",
                Team::USA,
                glam::Vec3::new(0.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_none()
    );
    let _ = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(-10.0, 0.0, 0.0),
        )
        .expect("cc");
    // Prove under-construction gate opens, then place completed tech buildings far apart.
    assert!(
        logic
            .create_object_under_construction(
                "AmericaSupplyCenter",
                Team::USA,
                glam::Vec3::new(100.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some()
    );
    let _ = logic
        .create_object(
            "AmericaSupplyCenter",
            Team::USA,
            glam::Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("supply");

    // WarFactory needs supply.
    assert!(
        logic
            .create_object_under_construction(
                "AmericaWarFactory",
                Team::USA,
                glam::Vec3::new(300.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some()
    );
    let _ = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(400.0, 0.0, 0.0),
        )
        .expect("wf");

    // Strategy needs WF OR Airfield (or_chain residual).
    assert!(
        logic
            .create_object_under_construction(
                "AmericaStrategyCenter",
                Team::USA,
                glam::Vec3::new(500.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some()
    );
    let _ = logic
        .create_object(
            "AmericaStrategyCenter",
            Team::USA,
            glam::Vec3::new(600.0, 0.0, 0.0),
        )
        .expect("sc");

    // PUC needs Strategy.
    assert!(
        logic
            .create_object_under_construction(
                AMERICA_PARTICLE_CANNON_UPLINK,
                Team::USA,
                glam::Vec3::new(700.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some(),
        "full USA SW tech climb residual"
    );
}

#[test]
fn superweapon_structure_requires_tech_building_prereq() {
    use crate::game_logic::host_superweapon_kindof::{
        AMERICA_PARTICLE_CANNON_UPLINK, GLA_SCUD_STORM,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0); // LegalBuild edge residual room
    // Shroud manager is process-global; these residuals are independent of
    // shroud, so pin fog off for deterministic parallel runs.
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    for name in [
        AMERICA_PARTICLE_CANNON_UPLINK,
        "AmericaStrategyCenter",
        GLA_SCUD_STORM,
        "GLAPalace",
    ] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure).set_health(2000.0);
        if name.contains("Particle") || name.contains("Scud") {
            t.add_kind_of(KindOf::FSSuperweapon);
        }
        logic.templates.insert(name.into(), t);
    }

    // Without Strategy Center: PUC construction blocked.
    assert!(
        logic
            .create_object_under_construction(
                AMERICA_PARTICLE_CANNON_UPLINK,
                Team::USA,
                glam::Vec3::ZERO,
            )
            .ok()
            .flatten()
            .is_none(),
        "PUC needs AmericaStrategyCenter"
    );
    // Place Strategy Center (fully built residual).
    let sc = logic
        .create_object(
            "AmericaStrategyCenter",
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("strategy");
    assert!(logic.host_object(sc).unwrap().is_constructed());
    assert!(
        logic
            .create_object_under_construction(
                AMERICA_PARTICLE_CANNON_UPLINK,
                Team::USA,
                glam::Vec3::new(200.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some(),
        "PUC allowed with Strategy Center"
    );

    // Scud needs Palace; USA without Palace blocked.
    assert!(
        logic
            .create_object_under_construction(
                GLA_SCUD_STORM,
                Team::USA,
                glam::Vec3::new(300.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_none()
    );
    let palace = logic
        .create_object("GLAPalace", Team::USA, glam::Vec3::new(400.0, 0.0, 0.0))
        .expect("palace");
    let _ = palace;
    assert!(
        logic
            .create_object_under_construction(
                GLA_SCUD_STORM,
                Team::USA,
                glam::Vec3::new(500.0, 0.0, 0.0),
            )
            .ok()
            .flatten()
            .is_some()
    );
}

#[test]
fn disabled_freezes_structure_superweapon_countdown() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);

    let mut t = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .add_kind_of(KindOf::Powered)
        .set_health(4000.0);
    // Retail PUC authors a SpecialPowerModule for the ParticleCannon strike
    // (structure-bound PublicTimer, no RequiredScience). C++ dispatch is
    // per-module (SpecialAbilityUpdate.cpp:284-288).
    t.special_power_modules.push(sw_module_fixture(
        "ModuleTag_ParticleUplinkCannonSpecialPower",
        "SpecialPowerParticleUplinkCannon",
        SpecialPowerType::ParticleCannon,
        1_800,
        None,
        false,
    ));
    logic
        .templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), t);

    let puc = logic
        .create_object(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("puc");
    // Start mid-recharge.
    if let Some(o) = logic.host_object_mut(puc) {
        o.template_mut().add_kind_of(KindOf::Powered);
        o.special_powers.cooldowns
            .insert(SpecialPowerType::ParticleCannon, 100.0);
        o.special_power_cooldown_remaining = 100.0;
        o.set_special_power_ready(false);
        o.set_status_disabled_underpowered(false);
    }
    // Tick while enabled: countdown advances.
    if let Some(o) = logic.host_object_mut(puc) {
        let _ = o.tick_timers(
            10.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let rem = o
            .special_powers.cooldowns
            .get(&SpecialPowerType::ParticleCannon)
            .copied()
            .unwrap_or(0.0);
        assert!((rem - 90.0).abs() < 0.01, "advanced to {rem}");
    }
    // Disable (underpowered residual) → freeze.
    if let Some(o) = logic.host_object_mut(puc) {
        o.set_status_disabled_underpowered(true);
        let _ = o.tick_timers(
            50.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let rem = o
            .special_powers.cooldowns
            .get(&SpecialPowerType::ParticleCannon)
            .copied()
            .unwrap_or(0.0);
        assert!(
            (rem - 90.0).abs() < 0.01,
            "frozen at {rem} while disabled (C++ getReadyFrame residual)"
        );
    }
    // Re-enable → resume.
    if let Some(o) = logic.host_object_mut(puc) {
        o.set_status_disabled_underpowered(false);
        let _ = o.tick_timers(
            5.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let rem = o
            .special_powers.cooldowns
            .get(&SpecialPowerType::ParticleCannon)
            .copied()
            .unwrap_or(0.0);
        assert!((rem - 85.0).abs() < 0.01, "resumed to {rem}");
    }
}

#[test]
fn disabled_underpowered_blocks_structure_superweapon_fire() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);

    let mut t = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .add_kind_of(KindOf::Powered)
        .set_health(4000.0);
    // Retail PUC authors one SpecialPowerModule (PublicTimer, not
    // SharedNSync); the ready gate requires that module evidence
    // (C++ SpecialPowerModule.cpp:88-94 ctor arms the authored reload).
    let secs = crate::game_logic::host_special_power_enum::special_power_reload_seconds(
        &SpecialPowerType::ParticleCannon,
    )
    .expect("puc reload");
    t.special_power_modules.push(sw_module_fixture(
        "ModuleTag_SuperweaponSpecialPower",
        "SpecialPowerParticleUplinkCannon",
        SpecialPowerType::ParticleCannon,
        (secs * 30.0).round() as u32,
        None,
        false,
    ));
    logic
        .templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), t);

    let puc = logic
        .create_object(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("puc");
    // Express ready (skip full recharge for fire gate residual).
    if let Some(o) = logic.host_object_mut(puc) {
        o.special_powers.cooldowns
            .remove(&SpecialPowerType::ParticleCannon);
        o.special_power_cooldown_remaining = 0.0;
        o.set_special_power_ready(true);
        o.template_mut().add_kind_of(KindOf::Powered);
        assert!(!o.is_disabled());
    }
    assert!(
        logic.is_special_power_ready_for(puc, &SpecialPowerType::ParticleCannon),
        "ready when powered"
    );

    // No power plants + PUC drain → underpowered after update.
    logic.update();
    {
        let o = logic.host_object(puc).expect("puc");
        assert!(
            o.status.disabled_underpowered,
            "PUC underpowered without plants"
        );
        assert!(o.is_disabled());
    }
    assert!(
        !logic.is_special_power_ready_for(puc, &SpecialPowerType::ParticleCannon),
        "C++ isDisabled blocks doSpecialPower residual"
    );
    assert!(
        !logic.consume_special_power_charge_for(puc, &SpecialPowerType::ParticleCannon),
        "consume blocked while disabled"
    );

    // Restore power plant residual → SW can fire again.
    let mut plant = ThingTemplate::new("AmericaColdFusionReactor");
    plant
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Powered);
    logic
        .templates
        .insert("AmericaColdFusionReactor".into(), plant);
    let plant_id = logic
        .create_object(
            "AmericaColdFusionReactor",
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("plant");
    if let Some(o) = logic.host_object_mut(plant_id) {
        o.power_provided = 20; // cover PUC 10 + plant self residual
        o.power_consumed = 0;
    }
    // Clear SW drain residual for margin, or keep and use 20.
    logic.update();
    {
        let o = logic.host_object(puc).expect("puc");
        assert!(!o.status.disabled_underpowered, "powered again after plant");
    }
    assert!(logic.is_special_power_ready_for(puc, &SpecialPowerType::ParticleCannon));
}

#[test]
fn structure_superweapon_creation_starts_full_recharge() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_special_power_enum::special_power_reload_seconds;
    use crate::game_logic::host_superweapon_kindof::{
        AMERICA_PARTICLE_CANNON_UPLINK, CHINA_NUCLEAR_MISSILE_LAUNCHER, GLA_SCUD_STORM,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0);
    // Shroud manager is process-global; pin fog off for deterministic runs.
    logic.set_skirmish_rules(false, true, false, true, 1.0);

    for name in [
        AMERICA_PARTICLE_CANNON_UPLINK,
        GLA_SCUD_STORM,
        CHINA_NUCLEAR_MISSILE_LAUNCHER,
        "GLAPalace",
        "AmericaStrategyCenter",
        "ChinaPropagandaCenter",
    ] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure).set_health(4000.0);
        if name.contains("Particle") || name.contains("Scud") || name.contains("Nuclear") {
            t.add_kind_of(KindOf::FSSuperweapon);
        }
        logic.templates.insert(name.into(), t);
    }
    // Tech prereq residual buildings (fully built).
    let _ = logic.create_object("GLAPalace", Team::USA, glam::Vec3::new(-50.0, 0.0, 0.0));
    // Retail SW structures author one SpecialPowerModule each (PublicTimer,
    // not SharedNSync): the C++ SpecialPowerModule ctor (SpecialPowerModule.cpp:88-94)
    // arms authored ReloadTime at creation (pre-built) or at construction completion.
    let sw_modules = [
        (
            AMERICA_PARTICLE_CANNON_UPLINK,
            SpecialPowerType::ParticleCannon,
            "SpecialPowerParticleUplinkCannon",
        ),
        (
            GLA_SCUD_STORM,
            SpecialPowerType::ScudStorm,
            "SpecialPowerScudStorm",
        ),
        (
            CHINA_NUCLEAR_MISSILE_LAUNCHER,
            SpecialPowerType::NuclearMissile,
            "SpecialPowerNuclearMissile",
        ),
    ];
    for (name, power, template) in sw_modules {
        let secs = special_power_reload_seconds(&power).expect("sw reload");
        let t = logic.templates.get_mut(name).unwrap();
        t.special_power_modules.push(sw_module_fixture(
            "ModuleTag_SuperweaponSpecialPower",
            template,
            power,
            (secs * 30.0).round() as u32,
            None,
            false,
        ));
    }

    let puc = logic
        .create_object(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("puc");
    let expected =
        special_power_reload_seconds(&SpecialPowerType::ParticleCannon).expect("puc reload");
    {
        let o = logic.host_object(puc).expect("puc obj");
        assert!(
            !o.is_special_power_ready(&SpecialPowerType::ParticleCannon),
            "PUC must start recharging, not ready-now"
        );
        let rem = o.special_power_countdown_seconds(&SpecialPowerType::ParticleCannon);
        assert!(
            (rem - expected).abs() < 0.01,
            "PUC reload {rem} vs expected {expected}"
        );
    }

    // Construction-complete path (dozer residual).
    let scud_uc = logic
        .create_object_under_construction(
            GLA_SCUD_STORM,
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("scud uc").expect("ObjectId");
    {
        let o = logic.host_object(scud_uc).expect("scud");
        // Under construction: not yet recharging (or ready default).
        assert!(
            o.is_special_power_ready(&SpecialPowerType::ScudStorm)
                || o.special_power_countdown_seconds(&SpecialPowerType::ScudStorm)
                    <= 0.0
        );
    }
    // Finish construction.
    if let Some(o) = logic.host_object_mut(scud_uc) {
        o.construction_percent = 1.0;
        o.set_status_under_construction(false);
    }
    logic.notify_structure_construction_complete(scud_uc).unwrap();
    let scud_cd = special_power_reload_seconds(&SpecialPowerType::ScudStorm).unwrap();
    {
        let o = logic.host_object(scud_uc).expect("scud done");
        assert!(!o.is_special_power_ready(&SpecialPowerType::ScudStorm));
        let rem = o.special_power_countdown_seconds(&SpecialPowerType::ScudStorm);
        assert!((rem - scud_cd).abs() < 0.01, "scud {rem} vs {scud_cd}");
    }

    let nuke = logic
        .create_object(
            CHINA_NUCLEAR_MISSILE_LAUNCHER,
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("nuke");
    let nuke_cd = special_power_reload_seconds(&SpecialPowerType::NuclearMissile).unwrap();
    {
        let o = logic.host_object(nuke).unwrap();
        assert!(!o.is_special_power_ready(&SpecialPowerType::NuclearMissile));
        let rem = o.special_power_countdown_seconds(&SpecialPowerType::NuclearMissile);
        assert!((rem - nuke_cd).abs() < 0.01);
    }
}

#[test]
fn superweapon_energy_production_drains_team_power() {
    use crate::game_logic::host_superweapon_kindof::{
        AMERICA_PARTICLE_CANNON_UPLINK, CHINA_NUCLEAR_MISSILE_LAUNCHER, GLA_SCUD_STORM,
        SUPERWEAPON_ENERGY_DRAIN,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    // Power plant residual so team has production.
    let mut plant = ThingTemplate::new("AmericaColdFusionReactor");
    plant
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Powered);
    logic
        .templates
        .insert("AmericaColdFusionReactor".into(), plant);
    let plant_id = logic
        .create_object(
            "AmericaColdFusionReactor",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("plant");
    if let Some(o) = logic.host_object_mut(plant_id) {
        // Explicit plant (BuildingType::PowerPlant default is also 10).
        o.power_provided = 10;
        o.power_consumed = 0;
    }

    for name in [
        AMERICA_PARTICLE_CANNON_UPLINK,
        CHINA_NUCLEAR_MISSILE_LAUNCHER,
        GLA_SCUD_STORM,
    ] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSSuperweapon);
        if name != GLA_SCUD_STORM {
            t.add_kind_of(KindOf::Powered);
        }
        logic.templates.insert(name.into(), t);
    }

    let puc = logic
        .create_object(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("puc");
    {
        let o = logic.host_object(puc).expect("puc obj");
        assert_eq!(o.power_provided, 0, "PUC does not produce");
        assert_eq!(
            o.power_consumed,
            SUPERWEAPON_ENERGY_DRAIN.abs(),
            "PUC EnergyProduction -10 residual"
        );
    }
    let scud = logic
        .create_object(GLA_SCUD_STORM, Team::USA, glam::Vec3::new(100.0, 0.0, 0.0))
        .expect("scud");
    {
        let o = logic.host_object(scud).expect("scud obj");
        assert_eq!(o.power_provided, 0);
        assert_eq!(o.power_consumed, 0, "Scud Storm unpowered residual");
    }
    let nuke = logic
        .create_object(
            CHINA_NUCLEAR_MISSILE_LAUNCHER,
            Team::USA,
            glam::Vec3::new(150.0, 0.0, 0.0),
        )
        .expect("nuke");
    {
        let o = logic.host_object(nuke).expect("nuke obj");
        assert_eq!(o.power_consumed, SUPERWEAPON_ENERGY_DRAIN.abs());
    }

    // Tick resources to recompute team power.
    logic.update();
    let player = logic
        .get_players()
        .values()
        .find(|p| p.team == Team::USA)
        .expect("usa");
    // plant 10 - PUC 10 - Nuke 10 - Scud 0 = -10 available
    assert_eq!(player.power_produced, 10);
    assert_eq!(player.power_consumed, 20);
    assert_eq!(player.power_available, -10);
}

#[test]
fn superweapon_max_simultaneous_blocks_second_when_limited() {
    use crate::game_logic::host_superweapon_kindof::{
        AMERICA_PARTICLE_CANNON_UPLINK, GLA_SCUD_STORM,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.override_world_size(2000.0, 2000.0); // LegalBuild edge residual room
    logic.set_skirmish_rules(false, true, true, true, 1.0); // fog off; limit_superweapons=true

    let mut puc = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    puc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(4000.0);
    logic
        .templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), puc);
    let mut scud = ThingTemplate::new(GLA_SCUD_STORM);
    scud.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(4000.0);
    logic.templates.insert(GLA_SCUD_STORM.into(), scud);
    // Tech prereqs residual for construction start gate.
    for tech in ["AmericaStrategyCenter", "GLAPalace"] {
        let mut t = ThingTemplate::new(tech);
        t.add_kind_of(KindOf::Structure).set_health(2000.0);
        logic.templates.insert(tech.into(), t);
    }
    let _ = logic.create_object(
        "AmericaStrategyCenter",
        Team::USA,
        glam::Vec3::new(-400.0, 0.0, 0.0),
    );
    let _ = logic.create_object("GLAPalace", Team::USA, glam::Vec3::new(-300.0, 0.0, 0.0));

    let first = logic
        .create_object_under_construction(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("first SW").expect("ObjectId");
    assert!(logic.host_object(first).is_some());
    // Second SW of any Superweapon link key blocked.
    // C++ construct refuses by returning NULL, not an engine error.
    assert!(
        matches!(
            logic.create_object_under_construction(
                AMERICA_PARTICLE_CANNON_UPLINK,
                Team::USA,
                glam::Vec3::new(450.0, 0.0, 0.0),
            ),
            Ok(None)
        ),
        "second PUC blocked"
    );
    assert!(
        matches!(
            logic.create_object_under_construction(
                GLA_SCUD_STORM,
                Team::USA,
                glam::Vec3::new(300.0, 0.0, 0.0),
            ),
            Ok(None)
        ),
        "Scud also counts as Superweapon link key residual"
    );
    // Unlimited when rule off.
    logic.set_skirmish_rules(false, true, false, true, 1.0);
    assert!(matches!(
        logic.create_object_under_construction(
            AMERICA_PARTICLE_CANNON_UPLINK,
            Team::USA,
            glam::Vec3::new(150.0, 0.0, 0.0),
        ),
        Ok(Some(_))
    ));
    // Other team still free under limit.
    logic.set_skirmish_rules(false, true, true, true, 1.0);
    ensure_test_player_for_team(&mut logic, Team::China);
    let _ = logic.create_object(
        "AmericaStrategyCenter",
        Team::China,
        glam::Vec3::new(600.0, 0.0, 0.0),
    );
    assert!(
        logic
            .create_object_under_construction(
                AMERICA_PARTICLE_CANNON_UPLINK,
                Team::China,
                glam::Vec3::new(700.0, 0.0, 0.0),
            )
            .is_ok()
    );
}

#[test]
fn science_purchase_expresses_shared_special_power_ready() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let pid = logic.get_player_by_team(Team::USA).map(|p| p.id).unwrap();
    // C++ SpecialPowerModule::onSpecialPowerCreation runs on each owned Object's
    // module that names the purchased science; the shared timer lives on the Player.
    for (name, template, power, science) in [
        (
            "TestA10Airfield",
            "SuperweaponA10ThunderboltMissileStrike1",
            SpecialPowerType::Airstrike,
            "SCIENCE_A10ThunderboltMissileStrike1",
        ),
        (
            "TestDaisyAirfield",
            "SuperweaponDaisyCutter",
            SpecialPowerType::DaisyCutter,
            "SCIENCE_DaisyCutter",
        ),
    ] {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Structure).set_health(1000.0);
        t.special_power_modules.push(sw_module_fixture(
            "ModuleTag_SharedPower",
            template,
            power,
            1_800,
            Some(science),
            true,
        ));
        logic.templates.insert(name.into(), t);
        logic
            .create_object_for_player(name, pid, glam::Vec3::ZERO)
            .expect("owner of the shared power module");
    }
    {
        let p = logic.get_player_mut(pid).unwrap();
        p.apply_faction_intrinsic_sciences();
        p.science_purchase_points = 5;
        // Simulate prior cooling for A10.
        p.authored_special_power_timers
            .insert("superweapona10thunderboltmissilestrike1".into(), 999.0);
    }
    assert!(logic.unlock_team_science(Team::USA, "SCIENCE_A10ThunderboltMissileStrike1"));
    let p = logic.get_player(pid).unwrap();
    assert!(p.has_unlocked_science("SCIENCE_A10ThunderboltMissileStrike1"));
    // C++ onSpecialPowerCreation: sharedNSync expressed ready-now.
    assert_eq!(
        p.authored_special_power_timers
            .get("superweapona10thunderboltmissilestrike1")
            .copied(),
        Some(0.0),
        "A10 must be ready-now after science creation"
    );
    assert!(logic.unlock_team_science(Team::USA, "SCIENCE_DaisyCutter"));
    let p = logic.get_player(pid).unwrap();
    assert_eq!(
        p.authored_special_power_timers
            .get("superweapondaisycutter")
            .copied(),
        Some(0.0)
    );
}

#[test]
fn shared_timer_ready_fires_eva_superweapon_ready() {
    // Structure PublicTimer SWs (PUC/Nuke/Scud) are not SharedNSync — ready EVA
    // fires from Object::tick_timers edge (below). Shared+PublicTimer science
    // powers do not map to SuperweaponReady EVA residual families.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    assert_eq!(logic.local_player_id(), Some(0));
    let mut t = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .add_kind_of(KindOf::Powered)
        .set_health(4000.0);
    logic
        .templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), t);
    // Fully built PUC without start_power_recharge path: create then set near-ready.
    // Use create_object (map-placed) which starts full recharge — then force remaining.
    let id = logic
        .create_object(AMERICA_PARTICLE_CANNON_UPLINK, Team::USA, glam::Vec3::ZERO)
        .expect("puc");
    // Power plant so underpowered does not freeze countdown residual.
    let mut plant = ThingTemplate::new("AmericaColdFusionReactor");
    plant
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Powered);
    logic
        .templates
        .insert("AmericaColdFusionReactor".into(), plant);
    let pid = logic
        .create_object(
            "AmericaColdFusionReactor",
            Team::USA,
            glam::Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("plant");
    if let Some(o) = logic.host_object_mut(pid) {
        o.power_provided = 20;
        o.power_consumed = 0;
    }
    if let Some(o) = logic.host_object_mut(id) {
        o.set_status_disabled_underpowered(false);
        o.special_powers.cooldowns
            .insert(SpecialPowerType::ParticleCannon, 0.05);
        o.special_power_cooldown_remaining = 0.05;
        o.set_special_power_ready(false);
    }
    assert!(logic.eva_superweapon_ready == 0);
    // Object tick_timers edge → try_eva_superweapon_ready residual.
    if let Some(o) = logic.host_object_mut(id) {
        let became = o.tick_timers(
            0.1,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        assert!(became, "PUC must become ready");
    }
    // GameLogic update path also calls try_eva on became_ready — call residual directly.
    logic.try_eva_superweapon_ready(id, Team::USA, AMERICA_PARTICLE_CANNON_UPLINK);
    assert!(
        logic.eva_superweapon_ready > 0,
        "structure SW ready edge must fire EVA SuperweaponReady residual"
    );
    assert!(
        !crate::game_logic::host_special_power_enum::special_power_uses_shared_synced_timer(
            &SpecialPowerType::ParticleCannon
        ),
        "PUC is structure-bound, not SharedNSync"
    );
    assert!(
        crate::game_logic::host_special_power_enum::special_power_is_structure_bound_public_timer(
            &SpecialPowerType::ParticleCannon
        )
    );
}

#[test]
fn presentation_structure_sw_timer_uses_object_cooldown() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_superweapon_kindof::AMERICA_PARTICLE_CANNON_UPLINK;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    assert_eq!(logic.local_player_id(), Some(0));
    let mut t = ThingTemplate::new(AMERICA_PARTICLE_CANNON_UPLINK);
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .add_kind_of(KindOf::Powered)
        .set_health(4000.0);
    // C++ InGameUI SuperweaponInfo rows come from authored SpecialPowerModule
    // records (structure-bound PublicTimer); a bare template owns no row.
    t.special_power_modules.push(sw_module_fixture(
        "ModuleTag_ParticleUplinkCannonSpecialPower",
        "SpecialPowerParticleUplinkCannon",
        SpecialPowerType::ParticleCannon,
        1_800,
        None,
        false,
    ));
    t.has_special_power_create = true;
    logic
        .templates
        .insert(AMERICA_PARTICLE_CANNON_UPLINK.into(), t);
    let id = logic
        .create_object_for_player(AMERICA_PARTICLE_CANNON_UPLINK, 0, glam::Vec3::ZERO)
        .expect("puc");
    // SpecialPowerCreate::onBuildComplete registers the structure's PublicTimer row.
    logic.on_structure_superweapon_creation(id);
    if let Some(o) = logic.host_object_mut(id) {
        // The structure's own authored SpecialPowerModule timer (C++
        // SpecialPowerModule::m_availableOnFrame) drives the HUD row.
        o.set_special_power_ready_seconds(&SpecialPowerType::ParticleCannon, 123.0);
    }
    // Player shared map must NOT drive structure SW HUD residual.
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.authored_special_power_timers
            .insert("specialpowerparticleuplinkcannon".into(), 1.0);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let row = frame
        .superweapon_timers()
        .iter()
        .find(|t| t.name.contains("Particle") || t.template_name.contains("Particle"))
        .expect("PUC timer row");
    assert!(row.unlocked);
    assert!(
        (row.remaining - 123.0).abs() < 0.01,
        "remaining {} must come from structure module not player shared 1.0",
        row.remaining
    );
    assert!(!row.ready);
    // Destroy structure → removeSuperweapon residual (row gone). A killer-less
    // destroy_object is the C++ GameLogic::destroyObject → DestroyDie /
    // InstantDeath immediate-removal path (no death-animation deferral).
    logic.destroy_object(id).unwrap();
    logic.process_destroy_list();
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 1).unwrap();
    assert!(
        frame2
            .superweapon_timers()
            .iter()
            .all(|t| !t.template_name.contains("Particle") && !t.name.contains("Particle")),
        "destroyed PUC removes PublicTimer row residual"
    );
}

#[test]
fn kill_grants_player_skill_points() {
    use crate::game_logic::host_rank_ui::skill_points_for_kill;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    assert_eq!(skill_points_for_kill(false, false, false, 0), 20);
    assert_eq!(skill_points_for_kill(true, false, false, 0), 200);
    assert_eq!(skill_points_for_kill(false, true, false, 0), 50);

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    // Skirmish players sit on distinct C++ alliance teams, so USA/GLA are
    // ENEMIES for scoreTheKill (Player::getRelationship default).
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.alliance_team = 1;
    }
    if let Some(p) = logic.get_player_mut_by_team(Team::GLA) {
        p.alliance_team = 2;
    }
    // Fresh skirmish-like SPP.
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.apply_faction_intrinsic_sciences();
        p.skill_points = 0;
        p.rank_level = 1;
    }

    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut rebel = ThingTemplate::new("GLAInfantryRebel");
    rebel.add_kind_of(KindOf::Infantry).set_health(100.0);
    rebel.experience_value = 20.0;
    rebel.experience_values = [20.0, 20.0, 40.0, 60.0];
    logic.templates.insert("GLAInfantryRebel".into(), rebel);

    let killer = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("killer");
    let victim = logic
        .create_object(
            "GLAInfantryRebel",
            Team::GLA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("victim");
    let skill_before = logic
        .get_player_by_team(Team::USA)
        .map(|p| p.skill_points)
        .unwrap_or(0);

    // C++ kill scoring runs through lethal Body damage, not direct destruction.
    logic.frame = 1;
    assert!(
        logic
            .apply_owned_damage(
                victim,
                1000.0,
                Some(killer),
                crate::game_logic::combat::DamageType::Bullet,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                None,
                &crate::game_logic::object::DamageHitContext::default(),
            )
            .expect("lethal owned damage")
            .expect("receiving Body")
            .destroyed
    );
    logic.process_destroy_list();

    let p = logic.get_player_by_team(Team::USA).expect("usa");
    assert!(
        p.skill_points >= skill_before + 20,
        "skill_points {} expected >= {}",
        p.skill_points,
        skill_before + 20
    );
}

#[test]
fn combat_kill_rank_up_acquires_science_wakes_power_notifies_script_and_feedback() {
    use crate::assets::ReceivingObjectContent;
    use crate::game_logic::Team;
    use game_engine::common::rts::science::{ScienceNameFacts, ScienceStore};
    use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
    use generals_sim::eva::EvaEvent;
    use std::sync::Arc;

    const SCIENCE: &str = "SCIENCE_KillRankPower";
    const POWER: &str = "SpecialPowerKillRankPower";
    let mut store = ScienceStore::new_owned();
    store
        .load_from_sources(&[(
            "fixture-science.ini",
            format!("Science {SCIENCE}\n IsGrantable = No\nEnd\n").as_bytes(),
            false,
        )])
        .unwrap();
    let facts = Arc::new(ScienceNameFacts::from_store(&store));
    let science_id = facts.science(SCIENCE).unwrap();

    let mut logic = GameLogic::new();
    let object_source = "Object AmericaInfantryRangerRankKill\n KindOf = INFANTRY SELECTABLE\n\
         Body = ActiveBody ModuleTag_Body\n MaxHealth = 100\n InitialHealth = 100\n End\n\
         Behavior = SpecialAbility ModuleTag_KillRankPower\n SpecialPowerTemplate = SpecialPowerKillRankPower\n End\nEnd\n\
         Object GLAInfantryRebelRankKill\n KindOf = INFANTRY SELECTABLE\n ExperienceValue = 200 200 200 200\n SkillPointValue = 200 200 200 200\n\
         Body = ActiveBody ModuleTag_Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n"
        .to_string();
    let mut actions = ReceivingActionDefinitions::default();
    actions
        .apply_source(
            &format!(
                "SpecialPower {POWER}\n Enum = SPECIAL_SPY_SATELLITE\n RequiredScience = {SCIENCE}\n SharedSyncedTimer = Yes\n ReloadTime = 300\nEnd\n"
            ),
            &facts,
        )
        .unwrap();
    logic
        .admit_receiving_module_content(
            ReceivingObjectContent::from_sources_with_catalogs(
                [("fixture-rank-objects.ini".to_string(), object_source)],
                facts,
                Arc::new(actions),
            )
            .unwrap(),
        )
        .unwrap();
    logic.install_owned_script_engine(
        gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap(),
    );
    {
        let mut gameplay = logic.world_services.common().ini.gameplay_defs.write();
        let ranks = &mut gameplay.rank;
        ranks.init();
        let mut rank1 = game_engine::common::ini::ini_rank::RankInfo::new();
        rank1.skill_points_needed = 0;
        ranks.add_rank(rank1).unwrap();
        let mut rank2 = game_engine::common::ini::ini_rank::RankInfo::new();
        rank2.skill_points_needed = 100;
        rank2.science_purchase_points_granted = 3;
        rank2.sciences_granted.push(science_id);
        ranks.add_rank(rank2).unwrap();
    }

    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    logic.get_player_mut(0).unwrap().alliance_team = 1;
    logic.get_player_mut(2).unwrap().alliance_team = 2;
    assert!(logic.select_local_player(Some(0)));
    logic
        .get_player_mut(0)
        .unwrap()
        .authored_special_power_timers
        .insert(POWER.to_ascii_lowercase(), 999.0);
    let killer = logic
        .create_object("AmericaInfantryRangerRankKill", Team::USA, glam::Vec3::ZERO)
        .expect("killer");
    let victim = logic
        .create_object("GLAInfantryRebelRankKill", Team::GLA, glam::Vec3::new(1.0, 0.0, 0.0))
        .expect("victim");

    logic.record_owned_score_the_kill(killer, victim);

    let player = logic.get_player(0).unwrap();
    assert_eq!(player.rank_level, 2);
    assert!(player.unlocked_sciences.contains(SCIENCE));
    assert!(player.science_purchase_points >= 3);
    assert_eq!(
        player
            .authored_special_power_timers
            .get(&POWER.to_ascii_lowercase())
            .copied(),
        Some(0.0),
        "addScience readies the shared special-power timer"
    );
    assert!(
        logic
            .script_interpreter()
            .unwrap()
            .events()
            .has_science(0, science_id, false),
        "rank-granted science must notify the receiving script interpreter"
    );
    assert!(logic.take_eva_requests().contains(&EvaEvent::GeneralLevelUp));
}

#[test]
fn civilian_and_ignored_in_gui_kills_grant_no_rank_points() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.skill_points = 0;
        p.rank_level = 1;
        p.alliance_team = 1;
    }
    if let Some(p) = logic.get_player_mut_by_team(Team::GLA) {
        p.alliance_team = 2;
    }
    let mut civ_player = Player::new(9, Team::Neutral, "Civilian", false);
    civ_player.is_alive = true;
    civ_player.alliance_team = 2;
    logic.players.insert(9, civ_player);

    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut civ = ThingTemplate::new("Civilian");
    civ.add_kind_of(KindOf::Infantry).set_health(50.0);
    civ.experience_value = 20.0;
    civ.experience_values = [20.0, 20.0, 40.0, 60.0];
    logic.templates.insert("Civilian".into(), civ);
    let mut dummy = ThingTemplate::new("AngryMobNexus");
    dummy.add_kind_of(KindOf::Infantry);
    dummy.add_kind_of(KindOf::IgnoredInGui);
    dummy.set_health(50.0);
    dummy.experience_value = 20.0;
    dummy.experience_values = [20.0, 20.0, 40.0, 60.0];
    logic.templates.insert("AngryMobNexus".into(), dummy);

    let killer = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("killer");
    let civilian = logic
        .create_object("Civilian", Team::Neutral, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("civ");
    let ignored = logic
        .create_object("AngryMobNexus", Team::GLA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("ignored");
    if let Some(v) = logic.host_object_mut(civilian) {
        v.last_damage_source = Some(killer);
        v.owner_player_id = Some(9);
    }
    if let Some(v) = logic.host_object_mut(ignored) {
        v.last_damage_source = Some(killer);
    }

    let _ = logic.mark_object_for_destruction(civilian, Some(Team::USA));
    logic.process_destroy_list();
    let _ = logic.mark_object_for_destruction(ignored, Some(Team::USA));
    logic.process_destroy_list();

    let p = logic.get_player_by_team(Team::USA).expect("usa");
    assert_eq!(
        p.skill_points, 0,
        "civilian and IGNORED_IN_GUI kills must not grant rank points"
    );
    let _ = killer;
}

#[test]
fn science_purchase_spends_points_not_supplies() {
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let pid = logic
        .get_player_by_team(Team::USA)
        .map(|p| p.id)
        .expect("usa");
    // Grant faction + rank residual prereqs and points.
    {
        let p = logic.get_player_mut(pid).unwrap();
        p.unlocked_sciences.insert("SCIENCE_AMERICA".into());
        p.unlocked_sciences.insert("SCIENCE_Rank1".into());
        p.science_purchase_points = 2;
        p.resources.supplies = 10_000;
    }
    let supplies_before = logic.get_player(pid).unwrap().resources.supplies;
    assert!(logic.player_can_purchase_science(pid, "SCIENCE_DaisyCutter"));
    assert!(logic.attempt_player_science_purchase(pid, "SCIENCE_DaisyCutter"));
    let p = logic.get_player(pid).unwrap();
    assert!(p.has_unlocked_science("SCIENCE_DaisyCutter"));
    assert_eq!(p.science_purchase_points, 1);
    assert_eq!(p.effective_supplies(), supplies_before);
    assert!(!logic.player_can_purchase_science(pid, "SCIENCE_MOAB"));
    logic.get_player_mut(pid).unwrap().science_purchase_points = 0;
    assert!(!logic.attempt_player_science_purchase(pid, "SCIENCE_PaladinTank"));

    // C++ addScience never sets bounty without the palace CashBountyPower module.
    let p = logic.get_player_mut(pid).unwrap();
    p.unlocked_sciences.insert("SCIENCE_GLA".into());
    p.unlocked_sciences.insert("SCIENCE_Rank3".into());
    p.science_purchase_points = 3;
    assert!(logic.attempt_player_science_purchase(pid, "SCIENCE_CashBounty1"));
    assert!(logic.attempt_player_science_purchase(pid, "SCIENCE_CashBounty2"));
    assert!((logic.get_player(pid).unwrap().cash_bounty_percent - 0.0).abs() < 1e-6);

}

#[test]
fn airfield_dock_reloads_countermeasures() {
    use generals_sim::combat::countermeasures::{
        FULL_LOAD_COUNTERMEASURES, aircraft_has_countermeasures_upgrade,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_COUNTERMEASURES;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);

    let mut af = ThingTemplate::new("AmericaAirfield");
    af.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(5000.0);
    // Retail AmericaAirfield authors ParkingPlace (NumRows/NumCols/HasRunways):
    // C++ ParkingPlaceBehaviorModuleData. FSAirfield KindOf alone admits no
    // aircraft stalls (thing.rs ParkingPlaceMetadata contract).
    af.parking_place = Some(crate::game_logic::ParkingPlaceMetadata {
        num_rows: 1,
        num_cols: 4,
        approach_height: 60.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: false,
        heal_amount_per_second: 0.0,
    });
    logic.templates.insert("AmericaAirfield".into(), af);

    let mut raptor = ThingTemplate::new("AmericaJetRaptor");
    raptor.add_kind_of(KindOf::Aircraft).set_health(160.0);
    logic.templates.insert("AmericaJetRaptor".into(), raptor);

    let af_id = logic
        .create_object("AmericaAirfield", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("af");
    // Ensure constructed residual for dock.
    if let Some(o) = logic.host_object_mut(af_id) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }

    let air = logic
        .create_object(
            "AmericaJetRaptor",
            Team::USA,
            glam::Vec3::new(5.0, 0.0, 0.0),
        )
        .expect("raptor");
    {
        let ai_entry_frame = logic.frame;
        let (o, fixture_partition_o) = logic.host_object_and_partition_mut(air).unwrap();
        o.apply_upgrade_tag(UPGRADE_AMERICA_COUNTERMEASURES);
        o.set_ai_state(
            AIState::Docked,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_contained_by_with_partition_owner(Some(af_id), true, fixture_partition_o);
        assert!(aircraft_has_countermeasures_upgrade(&o.applied_upgrades));
    }
    // Exhaust flares.
    {
        let st = logic.countermeasures.ensure(air);
        st.available = 0;
        st.volleys_fired = 5;
    }
    assert_eq!(logic.countermeasures.get(air).map(|s| s.available), Some(0));

    let _ = logic.tick_airfield_parking_heal();
    assert!(
        logic.countermeasures.total_reloads() > 0,
        "airfield dock must reload CM residual"
    );
    assert_eq!(
        logic.countermeasures.get(air).map(|s| s.available),
        Some(FULL_LOAD_COUNTERMEASURES)
    );
}

#[test]
fn countermeasures_diverts_projectile_direct_hits() {
    use generals_sim::combat::countermeasures::{
        EVASION_RATE, FULL_LOAD_COUNTERMEASURES, try_divert_missile,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_COUNTERMEASURES;
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    assert!((EVASION_RATE - 0.30).abs() < 1e-6);
    assert_eq!(FULL_LOAD_COUNTERMEASURES, 20);

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);

    let mut raptor = ThingTemplate::new("AmericaJetRaptor");
    raptor.add_kind_of(KindOf::Aircraft).set_health(160.0);
    logic.templates.insert("AmericaJetRaptor".into(), raptor);
    let mut buggy = ThingTemplate::new("GLAVehicleRocketBuggy");
    buggy.add_kind_of(KindOf::Vehicle).set_health(100.0);
    logic
        .templates
        .insert("GLAVehicleRocketBuggy".into(), buggy);

    let air = logic
        .create_object(
            "AmericaJetRaptor",
            Team::USA,
            glam::Vec3::new(0.0, 20.0, 0.0),
        )
        .expect("raptor");
    {
        let (o, fixture_partition_o) = logic.host_object_and_partition_mut(air).unwrap();
        o.set_position_with_partition_owner(
            glam::Vec3::new(0.0, 20.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_o,
        );
        o.status.airborne_target = true;
        o.apply_upgrade_tag(UPGRADE_AMERICA_COUNTERMEASURES);
        assert!(o.has_upgrade_tag(UPGRADE_AMERICA_COUNTERMEASURES));
    }
    let shooter = logic
        .create_object(
            "GLAVehicleRocketBuggy",
            Team::GLA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("buggy");

    // Unit residual: pure diversion rolls (registry path).
    let mut any = false;
    for f in 0..100u32 {
        if try_divert_missile(
            &mut logic.countermeasures,
            air,
            ObjectId(500 + f),
            f,
            true,
            &logic.logic_random,
        ) {
            any = true;
        }
    }
    assert!(any, "registry diversion residual");
    assert!(logic.countermeasures.total_diverts() > 0);

    // Negative integration regression: a directly constructed hitscan projectile
    // is not a WeaponTemplate projectile launch. C++ Weapon.cpp:1144-1155 reports
    // only inside the projectile-template branch; projectile update must not
    // rediscover or report it later.
    logic.countermeasures.clear();
    let weapon = Weapon {
        damage: 5.0,
        splash_radius: 0.0,
        ..Weapon::default()
    };
    let air_pos = glam::Vec3::new(0.0, 20.0, 0.0);
    let hp0 = logic.host_object(air).unwrap().health.current;
    for i in 0..60u32 {
        let pid = logic.combat_system.fire_projectile_ex(
            glam::Vec3::new(100.0, 20.0, 0.0),
            air_pos,
            &weapon,
            shooter,
            Some(air),
            f32::INFINITY, // hitscan residual
            false,
        );
        if let Some(p) = logic.combat_system.projectile_mut(pid) {
            p.position = air_pos;
            p.target_position = air_pos;
            p.target_id = Some(air);
            p.explosion_radius = 0.0;
            p.damage = 5.0;
            p.max_lifetime = 10.0;
            p.is_small_missile = true;
        }
        let _ = logic.combat_system.update_projectiles_with_countermeasures(
            1.0 / 30.0,
            &mut logic.objects,
            Some(&mut logic.countermeasures),
            1000 + i,
            &mut logic.health_events,
            &mut logic.ownership_events,
        );
    }
    assert_eq!(
        logic.countermeasures.total_reports(),
        0,
        "Direct-path hitscan damage must not synthesize a launch report"
    );
    let hp1 = logic
        .host_object(air)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    assert!(hp1 <= hp0);
    let _ = hp0;
    let _ = hp1;
    let _ = shooter;
}

#[test]
fn spy_drone_dynamic_shroud_grow_pulse() {
    use crate::game_logic::host_spy_drone::{
        SPY_DRONE_GROW_UPDATES_TO_FINAL, SPY_DRONE_REQUIRED_SCIENCE, SPY_DRONE_TEMPLATE,
        SPY_DRONE_VISION_RANGE, spy_drone_scan_radius_after_updates,
    };
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    if let Some(p) = logic.get_player_mut(0) {
        p.unlock_science(SPY_DRONE_REQUIRED_SCIENCE);
    }
    assert!(logic.activate_spy_drone(0, Team::USA, Vec3::new(200.0, 0.0, 200.0), None,));
    let act = logic.spy_drones().last().expect("activation");
    assert!(act.growing || act.grow_index > 0);
    assert!(act.radius + 0.01 < SPY_DRONE_VISION_RANGE || act.grow_index > 0);
    // Drive grow to final.
    for _ in 0..SPY_DRONE_GROW_UPDATES_TO_FINAL + 2 {
        logic.update_spy_drone_grow();
    }
    let act = logic.spy_drones().last().expect("activation");
    assert!(!act.growing, "grow pulse must complete");
    assert!((act.radius - SPY_DRONE_VISION_RANGE).abs() < 0.01);
    assert!(
        (spy_drone_scan_radius_after_updates(SPY_DRONE_GROW_UPDATES_TO_FINAL)
            - SPY_DRONE_VISION_RANGE)
            .abs()
            < 0.01
    );
    assert!(
        logic
            .host_objects()
            .registered_values()
            .any(|o| o.template_name == SPY_DRONE_TEMPLATE)
    );
}

#[test]
fn spy_drone_special_power_spawns_vehicle() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_spy_drone::{
        SPY_DRONE_REQUIRED_SCIENCE, SPY_DRONE_TEMPLATE,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    // Retail AmericaCommandCenter authors a SpyDrone SpecialPowerModule
    // (RequiredScience SCIENCE_SpyDrone, SharedNSync) — C++ SpecialPowerModule
    // dispatch is per-module (SpecialPower.cpp / Player::doFindSpecialPowerSourceObject).
    cc.special_power_modules.push(sw_module_fixture(
        "ModuleTag_SpyDroneSpecialPower",
        "SpecialSpyDrone",
        SpecialPowerType::SpyDrone,
        30_000,
        Some(SPY_DRONE_REQUIRED_SCIENCE),
        true,
    ));
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let cc1 = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc");
    // Science gate.
    assert!(!logic.is_special_power_ready_for(cc1, &SpecialPowerType::SpyDrone));
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.unlock_science(SPY_DRONE_REQUIRED_SCIENCE);
    }
    assert!(logic.is_special_power_ready_for(cc1, &SpecialPowerType::SpyDrone));
    let before = logic.host_objects().registered_len();
    assert!(logic.activate_spy_drone(0, Team::USA, glam::Vec3::new(50.0, 0.0, 50.0), Some(cc1),));
    assert!(logic.host_objects().registered_len() > before);
    let drone = logic
        .host_objects()
        .registered_values()
        .find(|o| o.template_name == SPY_DRONE_TEMPLATE)
        .expect("drone spawned");
    assert!(drone.is_alive());
    assert_eq!(drone.team, Team::USA);
    // Consume shared timer.
    assert!(logic.consume_special_power_charge_for(cc1, &SpecialPowerType::SpyDrone));
    assert!(!logic.is_special_power_ready_for(cc1, &SpecialPowerType::SpyDrone));
}

#[test]
fn special_power_required_science_gates_shared_superweapons() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    // Retail CC modules: DaisyCutter (RequiredScience), SpySatellite
    // (no RequiredScience), ParticleCannon (structure-bound, no science).
    // C++ dispatch is per-module (SpecialAbilityUpdate.cpp:284-288).
    cc.special_power_modules.push(sw_module_fixture(
        "ModuleTag_DaisyCutterSpecialPower",
        "SpecialDaisyCutter",
        SpecialPowerType::DaisyCutter,
        60_000,
        Some("SCIENCE_DaisyCutter"),
        true,
    ));
    cc.special_power_modules.push(sw_module_fixture(
        "ModuleTag_SpySatelliteSpecialPower",
        "SpecialSpySatellite",
        SpecialPowerType::SpySatellite,
        45_000,
        None,
        true,
    ));
    cc.special_power_modules.push(sw_module_fixture(
        "ModuleTag_ParticleUplinkCannonSpecialPower",
        "SpecialPowerParticleUplinkCannon",
        SpecialPowerType::ParticleCannon,
        1_800,
        None,
        false,
    ));
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let cc1 = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc1");
    // DaisyCutter requires SCIENCE_DaisyCutter.
    assert!(
        crate::game_logic::host_special_power_enum::special_power_required_science(
            &SpecialPowerType::DaisyCutter
        ) == Some("SCIENCE_DaisyCutter")
    );
    assert!(!logic.is_special_power_ready_for(cc1, &SpecialPowerType::DaisyCutter));
    // SpySatellite has no RequiredScience residual — ready without unlock.
    assert!(
        crate::game_logic::host_special_power_enum::special_power_required_science(
            &SpecialPowerType::SpySatellite
        )
        .is_none()
    );
    assert!(logic.is_special_power_ready_for(cc1, &SpecialPowerType::SpySatellite));
    // ParticleCannon structure SW: no science residual. The authored module
    // starts authored ReloadTime at creation (C++ SpecialPowerModule ctor
    // SpecialPowerModule.cpp:88-94), so the gate reads not-ready-recharging
    // rather than science-blocked.
    assert!(
        crate::game_logic::host_special_power_enum::special_power_required_science(
            &SpecialPowerType::ParticleCannon
        )
        .is_none()
    );
    assert!(
        !logic.is_special_power_ready_for(cc1, &SpecialPowerType::ParticleCannon),
        "authored module recharging after ctor arming"
    );
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.unlock_science("SCIENCE_DaisyCutter");
    }
    assert!(logic.is_special_power_ready_for(cc1, &SpecialPowerType::DaisyCutter));
    // Unit ability: no science gate.
    assert!(
        crate::game_logic::host_special_power_enum::special_power_required_science(
            &SpecialPowerType::TankHunterTnt
        )
        .is_none()
    );
}

#[test]
fn shared_synced_special_power_timer_is_player_wide() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    // Retail A10 Thunderbolt module: SharedNSync, RequiredScience, 240s timer.
    cc.special_power_modules.push(sw_module_fixture(
        "ModuleTag_A10ThunderboltMissileStrike",
        "SpecialAbilityA10ThunderboltMissileStrike",
        SpecialPowerType::Airstrike,
        7_200,
        Some("SCIENCE_A10ThunderboltMissileStrike1"),
        true,
    ));
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let cc1 = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc1");
    let cc2 = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("cc2");
    // RequiredScience residual: A10 needs SCIENCE_A10ThunderboltMissileStrike1.
    assert!(
        !logic.is_special_power_ready_for(cc1, &SpecialPowerType::Airstrike),
        "A10 blocked without science residual"
    );
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        assert!(p.unlock_science("SCIENCE_A10ThunderboltMissileStrike1"));
    }
    assert!(logic.is_special_power_ready_for(cc1, &SpecialPowerType::Airstrike));
    assert!(logic.is_special_power_ready_for(cc2, &SpecialPowerType::Airstrike));
    assert!(logic.consume_special_power_charge_for(cc1, &SpecialPowerType::Airstrike));
    // Second command center must share the A10 timer residual.
    assert!(
        !logic.is_special_power_ready_for(cc2, &SpecialPowerType::Airstrike),
        "shared synced A10 must block sibling CC"
    );
    assert!(
        !crate::game_logic::host_special_power_enum::special_power_uses_shared_synced_timer(
            &SpecialPowerType::TankHunterTnt
        )
    );
    assert!(
        crate::game_logic::host_special_power_enum::special_power_uses_shared_synced_timer(
            &SpecialPowerType::Airstrike
        )
    );
    // Tick 240s clears shared residual.
    logic.tick_shared_special_power_timers(240.0);
    if let Some(o) = logic.host_object_mut(cc1) {
        let _ = o.tick_timers(
            240.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    if let Some(o) = logic.host_object_mut(cc2) {
        let _ = o.tick_timers(
            240.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.is_special_power_ready_for(cc2, &SpecialPowerType::Airstrike));
}

#[test]
fn special_power_ready_uses_controlling_owner_not_first_faction() {
    // C++ SpecialPowerModule.cpp:278/386 getControllingPlayer — two USA
    // players must not share science or SharedSyncedTimer.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA0", true));
    logic.add_player(Player::new(1, Team::USA, "USA1", true));
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    cc.special_power_cooldown = 10.0;
    // Retail A10 Thunderbolt module (SharedNSync + RequiredScience) so the two
    // owners gate independently — C++ SpecialPowerModule.cpp:278/386
    // getControllingPlayer, not first same-faction slot.
    cc.special_power_modules.push(sw_module_fixture(
        "ModuleTag_A10ThunderboltMissileStrike",
        "SpecialAbilityA10ThunderboltMissileStrike",
        SpecialPowerType::Airstrike,
        7_200,
        Some("SCIENCE_A10ThunderboltMissileStrike1"),
        true,
    ));
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let cc0 = logic
        .create_object_for_player("AmericaCommandCenter", 0, glam::Vec3::ZERO)
        .expect("cc0");
    let cc1 = logic
        .create_object_for_player("AmericaCommandCenter", 1, glam::Vec3::new(100.0, 0.0, 0.0))
        .expect("cc1");
    if let Some(p) = logic.get_player_mut(0) {
        assert!(p.unlock_science("SCIENCE_A10ThunderboltMissileStrike1"));
    }
    assert!(
        logic.is_special_power_ready_for(cc0, &SpecialPowerType::Airstrike),
        "owner 0 unlocked A10 science"
    );
    assert!(
        !logic.is_special_power_ready_for(cc1, &SpecialPowerType::Airstrike),
        "owner 1 must not inherit owner 0 science"
    );
    if let Some(p) = logic.get_player_mut(1) {
        assert!(p.unlock_science("SCIENCE_A10ThunderboltMissileStrike1"));
    }
    assert!(logic.is_special_power_ready_for(cc1, &SpecialPowerType::Airstrike));
    assert!(logic.consume_special_power_charge_for(cc0, &SpecialPowerType::Airstrike));
    assert!(
        !logic.is_special_power_ready_for(cc0, &SpecialPowerType::Airstrike),
        "owner 0 A10 consumed"
    );
    assert!(
        logic.is_special_power_ready_for(cc1, &SpecialPowerType::Airstrike),
        "owner 1 SharedSyncedTimer must stay independent"
    );
}

#[test]
fn named_special_power_countdown_reaches_host_pause_and_set_ready() {
    // C++ ScriptActions.cpp:4066-4113 pauseCountdown / setReadyFrame.
    // Use a non-SharedNSync power so setReady/pause affect isReady (C++ isReady
    // for SharedNSync reads the player timer, not the module frame).
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, NamedSpecialPowerCountdownOp, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut unit = ThingTemplate::new("AmericaInfantryTankHunter");
    unit.add_kind_of(KindOf::Infantry).set_health(100.0);
    unit.special_power_modules
        .push(crate::game_logic::SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some("ModuleTag_TNT".into()),
            module_kind: crate::game_logic::SpecialPowerModuleKind::SpecialAbility,
            special_power_template: "SpecialAbilityTankHunterTNTAttack".into(),
            special_power_template_id: 1,
            command_power: Some(SpecialPowerType::TankHunterTnt),
            reload_time_frames: 0,
            required_science: None,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    logic
        .templates
        .insert("AmericaInfantryTankHunter".into(), unit);
    let id = logic
        .create_object("AmericaInfantryTankHunter", Team::USA, glam::Vec3::ZERO)
        .expect("hunter");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.name = "HeroCC".into();
    }
    logic.initialize_receiving_named_cache_for_fixture();
    let power = SpecialPowerType::TankHunterTnt;
    assert!(logic.is_special_power_ready_for(id, &power));
    assert!(logic.script_named_special_power_countdown(
        "HeroCC",
        "SpecialAbilityTankHunterTNTAttack",
        NamedSpecialPowerCountdownOp::Set,
        12,
    ));
    assert!(
        (logic
            .host_object(id)
            .unwrap()
            .special_power_countdown_seconds(&power)
            - 12.0)
            .abs()
            < 0.01
    );
    assert!(!logic.is_special_power_ready_for(id, &power));
    assert!(logic.script_named_special_power_countdown(
        "HeroCC",
        "SpecialAbilityTankHunterTNTAttack",
        NamedSpecialPowerCountdownOp::Add,
        3,
    ));
    assert!(
        (logic
            .host_object(id)
            .unwrap()
            .special_power_countdown_seconds(&power)
            - 15.0)
            .abs()
            < 0.01
    );
    assert!(logic.script_named_special_power_countdown(
        "HeroCC",
        "SpecialAbilityTankHunterTNTAttack",
        NamedSpecialPowerCountdownOp::Stop,
        0,
    ));
    assert!(
        logic
            .host_object(id)
            .unwrap()
            .is_special_power_countdown_paused(&power)
    );
    assert!(
        !logic.is_special_power_ready_for(id, &power),
        "paused countdown is not ready"
    );
}

#[test]
fn special_power_fire_notifies_script_engine_triggered() {
    // C++ SpecialPowerModule.cpp:513 notifyOfTriggeredSpecialPower.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut tpl = ThingTemplate::new("CC");
    tpl.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    logic.templates.insert("CC".into(), tpl);
    let caster = logic
        .create_object("CC", Team::USA, glam::Vec3::ZERO)
        .expect("caster");
    assert!(
        logic
            .queue_special_power_strike(
                &SpecialPowerType::Airstrike,
                caster,
                glam::Vec3::new(80.0, 0.0, 80.0),
            )
            .is_some()
    );
    let hit = logic.script_interpreter().is_some_and(|engine| {
        engine.events().has_player_event(
            PlayerEventKind::PowerTriggered,
            0,
            "SuperweaponA10ThunderboltMissileStrike",
            Some(caster.0),
            false,
        )
    });
    assert!(hit, "TRIGGERED condition must see host superweapon fire");
    logic.notify_script_engine_special_power_event(
        caster,
        &SpecialPowerType::SpySatellite,
        true,
        true,
    );
    let sat = logic.script_interpreter().is_some_and(|engine| {
        engine.events().has_player_event(
            PlayerEventKind::PowerTriggered,
            0,
            "SpecialPowerSpySatellite",
            Some(caster.0),
            false,
        ) && engine.events().has_player_event(
            PlayerEventKind::PowerCompleted,
            0,
            "SpecialPowerSpySatellite",
            Some(caster.0),
            false,
        )
    });
    assert!(sat, "instant powers notify TRIGGERED and COMPLETED");
}

#[test]
fn superweapon_fire_creates_view_object_reveal() {
    // C++ SpecialPowerModule.cpp:462-497 createViewObject range 250 / 30-40s.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let source = logic
        .create_object("AmericaCommandCenter", Team::USA, glam::Vec3::ZERO)
        .expect("source");
    let target = glam::Vec3::new(200.0, 0.0, 200.0);
    assert!(
        logic
            .queue_special_power_strike(&SpecialPowerType::Airstrike, source, target)
            .is_some()
    );
    assert!(
        logic.special_power_strikes().view_object_count() >= 1,
        "createViewObject must record a reveal"
    );
    let vo = &logic.special_power_strikes().view_objects()[0];
    assert!(
        (vo.range - 250.0).abs() < 0.1,
        "ViewObjectRange residual 250"
    );
    let dur = vo.duration_frames();
    assert!(
        dur == 900 || dur == 1_200,
        "ViewObjectDuration 30-40s, got {dur}"
    );
    assert_eq!(vo.source_object, source);
}

#[test]
fn special_power_cooldowns_are_independent_per_power() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    cc.special_power_cooldown = 10.0;
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc");
    let o = logic.host_object_mut(id).unwrap();
    assert!(o.is_special_power_ready(&SpecialPowerType::Airstrike));
    assert!(o.is_special_power_ready(&SpecialPowerType::SpySatellite));
    o.consume_special_power_charge(
        &SpecialPowerType::Airstrike,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    // A10 reloading must not block SpySatellite residual.
    assert!(!o.is_special_power_ready(&SpecialPowerType::Airstrike));
    assert!(o.is_special_power_ready(&SpecialPowerType::SpySatellite));
    o.consume_special_power_charge(
        &SpecialPowerType::SpySatellite,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(!o.is_special_power_ready(&SpecialPowerType::SpySatellite));
    // Tick 60s: spy sat (60s) clears, A10 (240s) remains.
    let _ = o.tick_timers(
        60.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(
        o.is_special_power_ready(&SpecialPowerType::SpySatellite),
        "spy remaining should clear at 60s"
    );
    assert!(
        !o.is_special_power_ready(&SpecialPowerType::Airstrike),
        "a10 should still be on 240s residual"
    );
    let a10_rem = o
        .special_powers.cooldowns
        .get(&SpecialPowerType::Airstrike)
        .copied()
        .unwrap_or(0.0);
    assert!((a10_rem - 180.0).abs() < 0.5, "a10_rem={a10_rem}");
}

#[test]
fn exact_power_module_readiness_uses_own_timer_pause_and_inverse_progress() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut cc = ThingTemplate::new("AmericaCommandCenterExactPower");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    let mut a10 = sw_module_fixture(
        "ModuleTag_A10",
        "SpecialPowerA10",
        SpecialPowerType::Airstrike,
        180,
        None,
        false,
    );
    a10.source_index = 3;
    let mut spy = sw_module_fixture(
        "ModuleTag_Spy",
        "SpecialPowerSpy",
        SpecialPowerType::SpySatellite,
        300,
        None,
        false,
    );
    spy.source_index = 7;
    cc.special_power_modules.push(a10.clone());
    cc.special_power_modules.push(spy.clone());
    logic.templates.insert("AmericaCommandCenterExactPower".into(), cc);
    let id = logic
        .create_object("AmericaCommandCenterExactPower", Team::USA, glam::Vec3::ZERO)
        .expect("cc");

    logic.host_object_mut(id).unwrap().special_powers.authored_special_power_timers.insert(3, (3.0, 0));
    assert_eq!(logic.exact_special_power_module_readiness(id, &a10), Some((false, 0.5)));
    assert_eq!(logic.exact_special_power_module_readiness(id, &spy), Some((true, 1.0)));

    logic.host_object_mut(id).unwrap().special_powers.authored_special_power_timers.insert(3, (3.0, 1));
    assert_eq!(logic.exact_special_power_module_readiness(id, &a10), Some((false, 0.5)));
    logic.host_object_mut(id).unwrap().special_powers.authored_special_power_timers.insert(3, (0.0, 1));
    assert_eq!(
        logic.exact_special_power_module_readiness(id, &a10),
        Some((false, 0.99999)),
        "a fully recharged but refcount-paused module is not ready"
    );
    assert_eq!(logic.exact_special_power_module_readiness(id, &spy), Some((true, 1.0)));
}

#[test]
fn special_power_reload_seconds_uses_retail_table() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_special_power_enum::special_power_reload_seconds;
    use crate::game_logic::host_tank_hunter::TNT_RELOAD_MS;
    use crate::game_logic::special_power_strikes::A10_STRIKE_RELOAD_MS;
    assert_eq!(
        special_power_reload_seconds(&SpecialPowerType::Airstrike),
        Some(A10_STRIKE_RELOAD_MS as f32 / 1000.0)
    );
    assert_eq!(
        special_power_reload_seconds(&SpecialPowerType::TankHunterTnt),
        Some(TNT_RELOAD_MS as f32 / 1000.0)
    );
    assert_eq!(
        special_power_reload_seconds(&SpecialPowerType::MissileDefenderLaserGuided),
        Some(0.0)
    );
    assert_eq!(
        special_power_reload_seconds(&SpecialPowerType::DetonateDirtyNuke),
        Some(30.0)
    );
    // Consume applies residual reload onto object cooldown remaining.
    let mut logic = GameLogic::new();
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    // Template default cooldown is often 10s — residual must override for A10.
    cc.special_power_cooldown = 10.0;
    logic.templates.insert("AmericaCommandCenter".into(), cc);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc");
    if let Some(o) = logic.host_object_mut(id) {
        assert!(o.is_special_power_ready(&SpecialPowerType::Airstrike));
        o.consume_special_power_charge(
            &SpecialPowerType::Airstrike,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        assert!(!o.special_power_ready);
        assert!(
            (o.special_power_cooldown_remaining - 240.0).abs() < 0.01,
            "remaining={}",
            o.special_power_cooldown_remaining
        );
    }
}

#[test]
fn infantry_capture_and_disguise_special_power_enum() {
    use crate::command_system::SpecialPowerType;
    use generals_sim::command::cpp_special_power_name;
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::RangerCaptureBuilding),
        Some("SPECIAL_INFANTRY_CAPTURE_BUILDING")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::RedGuardCaptureBuilding),
        Some("SPECIAL_INFANTRY_CAPTURE_BUILDING")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::RebelCaptureBuilding),
        Some("SPECIAL_INFANTRY_CAPTURE_BUILDING")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::DisguiseAsVehiclePower),
        Some("SPECIAL_DISGUISE_AS_VEHICLE")
    );
}

#[test]
fn hacker_lotus_microwave_special_power_enum() {
    use crate::command_system::SpecialPowerType;
    use generals_sim::command::cpp_special_power_name;
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::HackerDisableBuilding),
        Some("SPECIAL_HACKER_DISABLE_BUILDING")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::MicrowaveDisableBuilding),
        Some("SPECIAL_HACKER_DISABLE_BUILDING")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BlackLotusDisableVehicle),
        Some("SPECIAL_BLACKLOTUS_DISABLE_VEHICLE_HACK")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BlackLotusStealCash),
        Some("SPECIAL_BLACKLOTUS_STEAL_CASH_HACK")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BlackLotusCaptureBuilding),
        Some("SPECIAL_BLACKLOTUS_CAPTURE_BUILDING")
    );
}

#[test]
fn demo_and_burton_charge_special_power_enum() {
    use crate::command_system::SpecialPowerType;
    use generals_sim::command::cpp_special_power_name;
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::DemoRebelTimedCharges),
        Some("SPECIAL_TIMED_CHARGES")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BattleBusDemoTrapRollout),
        Some("SPECIAL_TIMED_CHARGES")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::DemoKellRemoteCharges),
        Some("SPECIAL_REMOTE_CHARGES")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BurtonRemoteCharges),
        Some("SPECIAL_REMOTE_CHARGES")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BurtonTimedCharges),
        Some("SPECIAL_TIMED_CHARGES")
    );
    // Plant residual APIs remain available for special-power completion.
    let mut logic = GameLogic::new();
    crate::fixture_content::admit_retail_remote_c4(&mut logic);
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    use crate::game_logic::{KindOf, ThingTemplate};
    let mut unit = logic.templates["AmericaInfantryColonelBurton"].clone();
    unit.add_kind_of(KindOf::Infantry).set_health(200.0);
    logic
        .templates
        .insert("AmericaInfantryColonelBurton".into(), unit);
    let mut structure = logic.templates["GLATunnelNetwork"].clone();
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    structure.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    structure.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("GLATunnelNetwork".into(), structure);
    let src = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("burton");
    let tgt = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(5.0, 0.0, 0.0),
        )
        .expect("struct");
    assert!(
        logic
            .place_timed_demo_charge(
                Team::USA,
                glam::Vec3::new(5.0, 0.0, 0.0),
                Some(src),
                Some(tgt),
                None,
            )
            .is_some()
    );
    // C++ UniqueSpecialObjectTargets (SpecialAbilityUpdate.cpp:146-147):
    // one C4 special object per target. Remote charge needs a second attach.
    let tgt2 = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(15.0, 0.0, 0.0),
        )
        .expect("struct2");
    assert!(
        logic
            .place_remote_demo_charge(
                Team::USA,
                glam::Vec3::new(15.0, 0.0, 0.0),
                Some(src),
                Some(tgt2),
            )
            .is_some()
    );
}

/// Fixture helper: author one retail-style SpecialPowerModule on a template.
/// C++ SpecialPower.ini / Object INI `Behavior = SpecialPowerModule` pairs
/// (command button power, RequiredScience, SharedNSync, PublicTimer, reload).
fn sw_module_fixture(
    tag: &str,
    template: &str,
    power: crate::command_system::SpecialPowerType,
    reload_frames: u32,
    science: Option<&str>,
    shared: bool,
) -> crate::game_logic::SpecialPowerModuleMetadata {
    crate::game_logic::SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some(tag.into()),
        module_kind: crate::game_logic::SpecialPowerModuleKind::SpecialAbility,
        special_power_template: template.into(),
        special_power_template_id: 1,
        command_power: Some(power),
        reload_time_frames: reload_frames,
        required_science: science.map(|s| s.to_string()),
        public_timer: !shared,
        shared_n_sync: shared,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
    }
}
