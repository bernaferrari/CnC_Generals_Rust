//! Actual installed Fortify chain and CPP's task-only nested-machine snapshots.
use super::*;
use crate::common::ModelConditionFlags;
use crate::modules::ai_world::AiWorld;
use crate::object::behavior::physics_update::PhysicsBehaviorModuleData;
use crate::object::body::active_body::ActiveBodyModuleData;
use crate::object::drawable::DrawableExt;
use crate::object::update::ai_update::dozer_ai_update::owned_state::DozerOwnedObservation;
use crate::object::update::ai_update::dozer_ai_update::{
    DozerAIUpdateModule, DozerAIUpdateModuleData, DozerTask,
};
use std::io::Cursor;
use std::sync::Mutex;
/// hq-2qedt.20: bind Common + Core stores on this test thread (standalone runs).
fn bind() {
    if game_engine::common::common_services::try_common_services().is_none() {
        game_engine::common::common_services::install_common_services(Arc::new(
            game_engine::common::common_services::CommonServices::new(),
        ));
    }
    if crate::system::engine_stores::try_active_services().is_none() {
        crate::system::engine_stores::install_active(crate::system::engine_stores::new_for_world());
    }
}
fn source_template() -> Arc<dyn ThingTemplate> {
    source_template_with_locomotor(ground())
}
fn source_template_with_locomotor(locomotor: crate::locomotor::LocomotorTemplate) -> Arc<dyn ThingTemplate> {
    bind();
    let mut base = DefaultThingTemplate::new("OwnedFortifyDozer".into());
    base.add_kind_of(KindOf::Vehicle);
    base.add_kind_of(KindOf::Dozer);
    let locomotor_name = locomotor.name.clone();
    crate::system::engine_stores::active_services().locomotor_store().register_template(locomotor);
    let mut data = DozerAIUpdateModuleData::default();
    data.bored_time = 120.0;
    data.base.set_locomotor_set_entries(
        crate::common::LocomotorSetType::Normal,
        vec![locomotor_name.into()],
    );
    Arc::new(EntryTemplate {
        base,
        modules: vec![
            TemplateModuleInfo {
                name: "ActiveBody".into(),
                module_tag: "FortifyDozerBody".into(),
                data: game_engine::common::thing::module::ModuleDataHandle::new(ActiveBodyModuleData {
                    max_health: 100.0,
                    initial_health: 100.0,
                    ..Default::default()
                }),
                interface_mask: ModuleInterfaceType::BODY,
            },
            TemplateModuleInfo {
                name: "DozerAIUpdate".into(),
                module_tag: "FortifyDozerAI".into(),
                data: game_engine::common::thing::module::ModuleDataHandle::new(data),
                interface_mask: ModuleInterfaceType::UPDATE,
            },
            TemplateModuleInfo {
                name: "PhysicsBehavior".into(),
                module_tag: "FortifyDozerPhysics".into(),
                data: game_engine::common::thing::module::ModuleDataHandle::new(PhysicsBehaviorModuleData::default()),
                interface_mask: ModuleInterfaceType::UPDATE | ModuleInterfaceType::COLLIDE,
            },
        ],
    })
}
fn target_template(is_scaffold: bool) -> Arc<dyn ThingTemplate> {
    let power = if is_scaffold { 12 } else { 0 };
    building_template("OwnedFortifyTarget", is_scaffold, power, 0)
}
fn building_template(name: &str, is_scaffold: bool, power: i32, bonus: i32) -> Arc<dyn ThingTemplate> {
    let mut base = DefaultThingTemplate::new(name.into());
    base.add_kind_of(KindOf::Structure);
    base.set_energy_production(power);
    base.set_energy_bonus(bonus);
    if power < 0 {
        base.add_kind_of(KindOf::Powered);
    }
    if is_scaffold {
        base.add_kind_of(KindOf::Score);
        base.set_build_time(0.1);
    }
    Arc::new(EntryTemplate {
        base,
        modules: vec![TemplateModuleInfo {
            name: "ActiveBody".into(),
            module_tag: "FortifyTargetBody".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new(ActiveBodyModuleData {
                max_health: 100.0,
                initial_health: 100.0,
                ..Default::default()
            }),
            interface_mask: ModuleInterfaceType::BODY,
        }],
    })
}
fn world() -> NativeMatch {
    bind();
    let mut game =
        NativeMatch::with_source_template(220.0, target_template(false), false, source_template());
    register_receiving_geometry(&mut game);
    game
}
fn register_receiving_geometry(game: &mut NativeMatch) {
    for object in [&game.source, &game.target] {
        let object = object.read().expect("read object for geometry registration");
        let pose = object.get_position();
        game.collision
            .partition_manager_mut()
            .register_object_oriented(
                object.get_id(),
                crate::object::collide::Coord3D::new(pose.x, pose.y, pose.z),
                crate::object::collide::collision_geometry::GeometryInfo::from_engine_geometry(
                    &object.get_geometry_info().shape,
                ),
                object.get_orientation(),
            )
            .expect("register object oriented geometry");
    }
}
fn ai(game: &NativeMatch) -> Arc<Mutex<dyn crate::modules::AIUpdateInterface>> {
    game.source
        .read()
        .expect("read source object")
        .get_ai_update_interface()
        .expect("installed AI update interface")
}
fn observation(game: &NativeMatch) -> DozerOwnedObservation {
    ai(game)
        .lock()
        .expect("lock AI update")
        .get_dozer_ai_update_interface_mut()
        .expect("dozer AI update interface")
        .owned_state_observation_for_test()
        .expect("dozer owned state observation")
}
fn idle(game: &mut NativeMatch, frame: u32) {
    let runtime = ai(game);
    game.operate(frame, |world| {
        runtime
            .lock()
            .expect("lock AI update")
            .execute_command_with_world(
                &crate::ai::AiCommandParams::new(
                    crate::ai::AiCommandType::Idle,
                    CommandSourceType::FromAi,
                ),
                world,
            )
    })
    .expect("execute Idle command");
}
fn request(game: &mut NativeMatch, frame: u32) {
    idle(game, frame);
    let runtime = ai(game);
    let target = game.target.read().expect("read target object").get_id();
    game.operate(frame, |world| {
        runtime
            .lock()
            .expect("lock AI update")
            .request_dozer_fortify_with_world(target, world)
    })
    .expect("request dozer Fortify");
}
fn advance(game: &mut NativeMatch, frame: u32) {
    game.operate(frame, |world| {
        world.process_enter_path_queue(10)?;
        world.tick_owned_updates(frame)
    })
    .expect("advance path queue and owned updates");
}

#[test]
fn core_frame_completes_the_receiving_dozer_scaffold_once_and_sends_it_to_end_dock() {
    use crate::common::ObjectStatusTypes;
    let mut locomotor = ground();
    locomotor.name = "NativeConstructionGround".into();
    locomotor.max_turn_rate = 0.2;
    let mut game = NativeMatch::with_source_template(
        220.0, target_template(true), false, source_template_with_locomotor(locomotor),
    );
    register_receiving_geometry(&mut game);
    let peer = world();
    game.players.set_local_player_index(0);
    idle(&mut game, 0);
    let builder_id = game.source.read().expect("read source object").get_id();
    let scaffold_id = game.target.read().expect("read target object").get_id();
    assert_eq!(scaffold_id, peer.target.read().expect("read peer target").get_id());
    let peer_progress = peer.target.read().expect("read peer target").get_construction_percent();
    let player = game.players.get_player(0).expect("player 0").clone();
    let peer_player = peer.players.get_player(0).expect("peer player 0").clone();
    {
        let mut player = player.write().expect("write player 0");
        player.get_energy_mut().add_power_consumption(2);
        player.add_radar(false);
        player.disable_radar();
    }
    let initial_power = player.read().expect("read player 0").get_energy().get_power();
    let initial_score = player.read().expect("read player 0").get_score_keeper().get_total_buildings_built();
    let peer_power = peer_player.read().expect("read peer player 0").get_energy().get_power();
    let peer_score = peer_player.read().expect("read peer player 0").get_score_keeper().get_total_buildings_built();
    let position = *game.target.read().expect("read target object").get_position();
    let start_dock = position - Coord3D::new(30.0, 0.0, 0.0);
    // Original newTask uses one location for Start and Action and places
    // End five path cells outward. Reproduce the actor parked one unit short.
    let end_dock = start_dock - Coord3D::new(50.0, 0.0, 0.0);
    let builder = Arc::clone(&game.source);
    game.operate(0, |world| {
        world.set_object_position_handle(&builder, &(start_dock - Coord3D::X))
    }).expect("position builder at start dock");
    {
        let mut scaffold = game.target.write().expect("write target scaffold");
        scaffold.set_builder_id(builder_id);
        scaffold.set_construction_percent(0.0);
        scaffold.set_status(ObjectStatusTypes::UnderConstruction.into(), true);
    }
    let runtime = ai(&game);
    runtime
        .lock()
        .expect("lock AI update")
        .get_dozer_ai_update_interface_mut()
        .expect("dozer AI update interface")
        .admit_placed_build(
            &game.target.read().expect("read target scaffold"),
            start_dock,
            3,
            0.0,
            1,
        )
        .expect("admit placed build");
    let frame = |game: &mut NativeMatch, frame| {
        game.with_native_services(frame, |factory, players, services, scheduler| {
            crate::modules::ai_native_world::update_game_logic_with_native_modules(
                factory, players, services, scheduler, || None,
            )
        })
        .expect("run native game logic frame")
    };

    let mut previous_progress = 0.0;
    let mut saw_progress = false;
    let finished_at = (1..=120).find(|&now| {
        frame(&mut game, now);
        let progress = game.target.read().expect("read target scaffold").get_construction_percent();
        if progress == crate::object::CONSTRUCTION_COMPLETE {
            return true;
        }
        assert!(progress >= previous_progress, "construction regressed at {now}: {previous_progress} -> {progress}");
        saw_progress |= progress > 0.0;
        previous_progress = progress;
        false
    }).expect("scheduled Dozer did not finish its live scaffold");
    assert!(saw_progress);
    assert_eq!(observation(&game).current_task, DozerTask::Invalid);
    assert!(!game.target.read().expect("read target scaffold").test_status(ObjectStatusTypes::UnderConstruction));
    assert_eq!(player.read().expect("read player 0").get_score_keeper().get_total_buildings_built(), initial_score + 1);
    assert_eq!(player.read().expect("read player 0").get_energy().get_power(), initial_power + 12);
    assert_eq!(game.power_radar_edges, [(0, true, finished_at)]);
    let finish_position = *game.source.read().expect("read source object").get_position();
    let departure_goal = runtime.lock().expect("lock AI update").get_goal_position().expect("completion must issue an inherited MoveTo");
    assert!(departure_goal.distance(end_dock) <= 10.0, "unexpected departure goal {departure_goal:?} for dock {end_dock:?}");
    for now in finished_at + 1..=finished_at + 60 {
        frame(&mut game, now);
    }
    let departed = *game.source.read().expect("read source object").get_position();
    assert!(departed.distance(departure_goal) < finish_position.distance(departure_goal),
        "Dozer did not approach its End goal {departure_goal:?}: {finish_position:?} -> {departed:?}");
    assert_eq!(player.read().expect("read player 0").get_score_keeper().get_total_buildings_built(), initial_score + 1);
    assert_eq!(game.dirty_ui.iter().filter(|&&id| id == scaffold_id).count(), 1);
    assert_eq!(peer.target.read().expect("read peer target").get_construction_percent(), peer_progress);
    assert_eq!(peer_player.read().expect("read peer player 0").get_energy().get_power(), peer_power);
    assert_eq!(peer_player.read().expect("read peer player 0").get_score_keeper().get_total_buildings_built(), peer_score);
    assert!(peer.power_radar_edges.is_empty());
}

fn ground() -> crate::locomotor::LocomotorTemplate {
    let mut loco = crate::locomotor::LocomotorTemplate::new("NativeEnterGround".into());
    loco.surfaces = crate::locomotor::SURFACE_GROUND;
    loco.max_speed = 3.0;
    loco.acceleration = 0.1;
    loco
}
#[test]
fn canceled_dozer_path_queue_entry_is_drained_without_touching_same_id_peer() {
    // AIUpdate.cpp:378-382 returns before inspecting the path family when
    // an earlier command has already cleared m_waitingForPath.
    let mut game = world();
    let mut peer = world();
    idle(&mut game, 10);
    idle(&mut peer, 10);
    let id = game.source.read().expect("read source object").get_id();
    assert_eq!(id, peer.source.read().expect("read peer source").get_id());
    // A live object with no installed AI is skipped before the later dozer,
    // just like a removed object in the original queue.
    let target = game.target.read().expect("read target object").get_id();
    assert!(game.pathfinder.queue_for_path(target));
    assert!(game.pathfinder.queue_for_path(id));
    assert!(peer.pathfinder.queue_for_path(id));
    let before = *game.source.read().expect("read source object").get_position();
    let peer_before = *peer.source.read().expect("read peer source").get_position();

    let mut processed = 0;
    for frame in 11..14 {
        processed += game
            .operate(frame, |world| world.process_enter_path_queue(10))
            .expect("process enter path queue");
    }
    assert_eq!(processed, 2);
    assert_eq!(*game.source.read().expect("read source object").get_position(), before);
    assert_eq!(*peer.source.read().expect("read peer source").get_position(), peer_before);
    let mut peer_processed = 0;
    for frame in 11..14 {
        peer_processed += peer
            .operate(frame, |world| world.process_enter_path_queue(10))
            .expect("process peer enter path queue");
    }
    assert_eq!(peer_processed, 1, "the other factory retained its own ring entry");
    assert_eq!(*peer.source.read().expect("read peer source").get_position(), peer_before);
}

#[test]
fn actual_fortify_runs_installed_ai_and_physics_without_moving_same_id_peer() {
    let mut game = world();
    let peer = world();
    request(&mut game, 10);
    let peer_before = observation(&peer);
    let start = *game.source.read().expect("read source object").get_position();
    let mut phases = Vec::new();
    for frame in 11..200 {
        advance(&mut game, frame);
        let state = observation(&game);
        phases.push((frame, state));
        if state.action == 2 {
            break;
        }
    }
    let state = observation(&game);
    assert_eq!(state.primary, 3, "actual phases={phases:?}");
    assert_eq!(state.action, 2, "actual phases={phases:?}");
    assert_eq!(state.current_task, DozerTask::Fortify);
    assert!(
        game.source.read().expect("read source object").get_position().x > start.x + 20.0,
        "actual scheduled Physics must move toward the task"
    );
    assert_eq!(observation(&peer), peer_before);
    assert_eq!(*peer.source.read().expect("read peer source").get_position(), start);
    let target_health = game
        .target
        .read()
        .expect("read target object")
        .get_body_module()
        .expect("target body module")
        .lock()
        .expect("lock target body module")
        .get_health();
    advance(&mut game, 200);
    assert_eq!(observation(&game).action, 2);
    assert_eq!(
        game.target
            .read()
            .expect("read target object")
            .get_body_module()
            .expect("target body module")
            .lock()
            .expect("lock target body module")
            .get_health(),
        target_health,
        "original Fortify body has no invented upgrade or healing"
    );
}
#[test]
fn core_frame_drives_native_dozer_and_pathfinder_to_its_dock() {
    let mut game = world();
    let peer = world();
    request(&mut game, 10);

    let peer_state = observation(&peer);
    let peer_pose = *peer.source.read().expect("read peer source").get_position();
    let start = *game.source.read().expect("read source object").get_position();
    let mut arrived_at = None;
    for frame in 11..200 {
        game.with_native_services(frame, |factory, players, services, scheduler| {
            super::super::ai_native_world::update_game_logic_with_native_modules(
                factory, players, services, scheduler, || None,
            )
        })
        .expect("run native game logic frame");
        if observation(&game).action == 2 {
            arrived_at = Some(frame);
            break;
        }
    }

    assert!(arrived_at.is_some(), "the game frame never advanced Fortify to its action");
    assert_eq!(observation(&game).current_task, DozerTask::Fortify);
    assert!(game.source.read().expect("read source object").get_position().x > start.x + 20.0);
    assert_eq!(observation(&peer), peer_state);
    assert_eq!(*peer.source.read().expect("read peer source").get_position(), peer_pose);
}

#[test]
fn missing_action_target_returns_to_pick_then_cancels_without_peer_task_loss() {
    let mut game = world();
    let mut peer = world();
    request(&mut game, 10);
    request(&mut peer, 10);
    advance(&mut game, 11);
    advance(&mut game, 12);
    assert_eq!(observation(&game).action, 1);
    let target = game.target.read().expect("read target object").get_id();
    game.operate(12, |world| world.destroy_object_owned(target))
        .expect("destroy target object");
    assert_eq!(game.dispose_destroyed(12).expect("dispose destroyed target"), 1);
    advance(&mut game, 13);
    assert_eq!(observation(&game).action, 0);
    advance(&mut game, 14);
    assert_eq!(observation(&game).primary, 0);
    assert_eq!(observation(&game).current_task, DozerTask::Invalid);
    assert!(
        !ai(&game)
            .lock()
            .expect("lock AI update")
            .get_dozer_ai_update_interface_mut()
            .expect("dozer AI update interface")
            .is_any_task_pending()
    );
    assert!(
        ai(&peer)
            .lock()
            .expect("lock peer AI update")
            .get_dozer_ai_update_interface_mut()
            .expect("peer dozer AI update interface")
            .is_task_pending(DozerTask::Fortify)
    );
}



fn energy_balance(player: &RwLock<Player>) -> (i32, i32) {
    let player = player.read().expect("read player");
    let energy = player.get_energy();
    (energy.production(), energy.consumption())
}



#[test]
fn target_disappearing_during_action_returns_idle_but_retains_original_pending_task() {
    let mut game = world();
    let peer = world();
    request(&mut game, 10);
    let mut action_frame = None;
    for frame in 11..200 {
        advance(&mut game, frame);
        if observation(&game).action == 2 {
            action_frame = Some(frame);
            break;
        }
    }
    let frame = action_frame.expect("real movement must reach the action state");
    let target = game.target.read().expect("read target object").get_id();
    game.operate(frame, |world| world.destroy_object_owned(target))
        .expect("destroy target object");
    assert_eq!(game.dispose_destroyed(frame).expect("dispose destroyed target"), 1);
    let peer_before = observation(&peer);
    advance(&mut game, frame + 1);
    assert_eq!(observation(&game).primary, 0);
    assert_eq!(observation(&game).current_task, DozerTask::Invalid);
    assert!(
        ai(&game)
            .lock()
            .expect("lock AI update")
            .get_dozer_ai_update_interface_mut()
            .expect("dozer AI update interface")
            .is_task_pending(DozerTask::Fortify),
        "CPP DoAction failure exits primary without canceling the queued task"
    );
    assert_eq!(observation(&peer), peer_before);
    assert!(peer.factory.get_object(target).is_some());
}




#[test]
fn deletion_cancels_frame_zero_target_before_later_construction_cleanup() {
    // CPP2030: pending means nonzero target ID even at order frame zero.
    // CPP2094 clears that ID during cancellation, before onDelete's cleanup
    // pass. Clearing this former target's flag would reverse the real order.
    let mut game = world();
    let peer = world();
    request(&mut game, 0);
    let flag = ModelConditionFlags::ACTIVELY_BEING_CONSTRUCTED;
    let target_id = game.target.read().expect("read target object").get_id();
    let draw = Arc::new(RwLock::new(crate::object::drawable::Drawable::new(
        target_id,
        target_id,
        "OwnedFortifyTarget".into(),
        crate::object::drawable::DrawableType::Static,
    )));
    let peer_draw = Arc::new(RwLock::new(crate::object::drawable::Drawable::new(
        target_id,
        target_id,
        "OwnedFortifyTarget".into(),
        crate::object::drawable::DrawableType::Static,
    )));
    game.target
        .write()
        .expect("write target object")
        .set_drawable(Some(draw.clone()));
    peer.target
        .write()
        .expect("write peer target")
        .set_drawable(Some(peer_draw.clone()));
    game.target
        .write()
        .expect("write target object")
        .set_model_condition_state(flag);
    peer.target
        .write()
        .expect("write peer target")
        .set_model_condition_state(flag);
    let id = game.source.read().expect("read source object").get_id();
    game.operate(1, |world| world.destroy_object_owned(id))
        .expect("destroy source object");
    assert!(
        draw.read()
            .expect("read target drawable")
            .get_model_conditions()
            .contains(flag)
    );
    assert!(
        peer_draw
            .read()
            .expect("read peer target drawable")
            .get_model_conditions()
            .contains(flag)
    );
    assert!(
        !ai(&game)
            .lock()
            .expect("lock AI update")
            .get_dozer_ai_update_interface_mut()
            .expect("dozer AI update interface")
            .is_any_task_pending()
    );
    assert_eq!(observation(&game).current_task, DozerTask::Invalid);
    assert_eq!(
        ai(&game)
            .lock()
            .expect("lock AI update")
            .get_current_state_id(),
        Some(crate::ai::states::AIStateType::Idle as u32)
    );
    assert_eq!(observation(&game).primary, 0);
    assert!(game.factory.get_object(id).is_some());
    assert_eq!(game.dispose_destroyed(1).expect("dispose destroyed source"), 1);
}

/// hq-2qedt.68: the shared with_source_at fixture constructs owned bodies
/// (BodyDefinitionCatalog present), so ordinary owned damage is admitted.
#[test]
fn shared_fixture_bodies_admit_owned_damage() {
    let mut game = world();
    let owner = Arc::clone(&game.source);
    let mut damage = crate::damage::DamageInfo::default();
    damage.input.source_id = game.target.read().expect("read target object").get_id();
    damage.input.damage_type = crate::damage::DamageType::Explosion;
    damage.input.amount = 10.0;
    let dealt = game.operate(1, |world| world.attempt_damage_owned(&owner, &mut damage));
    assert!(dealt.is_ok(), "owned damage must be admitted: {dealt:?}");
}

/// CPP ActiveBody DAMAGE_KILLPILOT sets DISABLED_UNMANNED without hull damage
/// (then aiIdle + neutral team). GameLogic.cpp:3678 skips AIUpdate while any
/// disabled flag outside DISABLED_HELD is set (AIUpdate.h:282), so the unmanned
/// dozer's primary machine freezes in Fortify with its task intact.
#[test]
fn kill_pilot_unmans_acting_dozer_freezing_fortify_without_peer_change() {
    use crate::common::DisabledType;
    let mut game = world();
    let mut peer = world();
    request(&mut game, 10);
    request(&mut peer, 10);
    let mut action_frame = None;
    for frame in 11..200 {
        advance(&mut game, frame);
        advance(&mut peer, frame);
        if observation(&game).action == 2 {
            action_frame = Some(frame);
            break;
        }
    }
    let frame = action_frame.expect("real movement must reach the action state");
    assert_eq!(
        game.source.read().expect("read source object").get_id(),
        peer.source.read().expect("read peer source").get_id(),
        "separate worlds reuse the same dozer ID"
    );
    let peer_before = observation(&peer);
    let owner = Arc::clone(&game.source);
    let source = game.target.read().expect("read target object").get_id();
    let mut damage = crate::damage::DamageInfo::default();
    damage.input.source_id = source;
    damage.input.damage_type = crate::damage::DamageType::KillPilot;
    damage.input.amount = 50.0;
    assert_eq!(
        game.operate(frame, |world| world
            .attempt_damage_owned(&owner, &mut damage)),
        Ok(0.0)
    );
    {
        let dozer = owner.read().expect("read owner object");
        assert!(dozer.is_disabled_by_type(DisabledType::DisabledUnmanned));
        assert!(!dozer.is_effectively_dead());
        assert_eq!(
            dozer
                .get_body_module()
                .expect("dozer body module")
                .lock()
                .expect("lock dozer body module")
                .get_health(),
            100.0
        );
    }
    let frozen = observation(&game);
    for step in 1..6 {
        advance(&mut game, frame + step);
    }
    let after = observation(&game);
    assert_eq!(after, frozen, "unmanned AIUpdate is not processed");
    assert_eq!(after.primary, 3, "primary stays DOZER_PRIMARY_FORTIFY");
    assert_eq!(after.current_task, DozerTask::Fortify);
    assert_eq!(observation(&peer), peer_before);
    assert!(
        !peer
            .source
            .read()
            .expect("read peer source")
            .is_disabled_by_type(DisabledType::DisabledUnmanned)
    );
}

