//! Actual installed OTHER locomotion, Physics and waypoint ownership controls.
use super::*;
use crate::common::{AsciiString, LocomotorSetType};
use crate::locomotor::{LocomotorTemplate};
use crate::modules::{AIUpdateInterface, ai_world::AiWorld};
use crate::object::behavior::physics_update::PhysicsBehaviorModuleData;
use crate::object::body::active_body::ActiveBodyModuleData;
use crate::object::update::AIUpdateModuleData;

fn new_game(name: &str) -> NativeMatch {
    new_game_with(name, false)
}

fn new_game_with(name: &str, rider_change_bike: bool) -> NativeMatch {
    let mut base = DefaultThingTemplate::new(name.into());
    base.add_kind_of(if rider_change_bike {
        KindOf::Vehicle
    } else {
        KindOf::Infantry
    });
    let locomotor_name = format!("{name}Loco");
    let mut locomotor = LocomotorTemplate::new(locomotor_name.clone());
    // Keep the original factory controls' OTHER defaults, not infantry TWO_LEGS.
    locomotor.surfaces = crate::locomotor::SURFACE_GROUND;
    locomotor.max_speed = 3.0;
    locomotor.acceleration = 0.1;
    locomotor.max_turn_rate = 0.1;
    crate::system::engine_stores::active_services().locomotor_store().register_template(locomotor);
    let mut ai_data = AIUpdateModuleData::default();
    ai_data.set_locomotor_set_entries(
        LocomotorSetType::Normal,
        vec![AsciiString::from(locomotor_name.as_str())],
    );
    let mut body = ActiveBodyModuleData::default();
    body.max_health = 100.0;
    body.initial_health = 100.0;
    let mut modules = vec![
            TemplateModuleInfo {
                name: "ActiveBody".into(),
                module_tag: "WaypointBody".into(),
                data: game_engine::common::thing::module::ModuleDataHandle::new(body),
                interface_mask: ModuleInterfaceType::BODY,
            },
            TemplateModuleInfo {
                name: "AIUpdateInterface".into(),
                module_tag: "WaypointAI".into(),
                data: game_engine::common::thing::module::ModuleDataHandle::new(ai_data),
                interface_mask: ModuleInterfaceType::UPDATE,
            },
            TemplateModuleInfo {
                name: "PhysicsBehavior".into(),
                module_tag: "WaypointPhysics".into(),
                data: game_engine::common::thing::module::ModuleDataHandle::new(PhysicsBehaviorModuleData::default()),
                interface_mask: ModuleInterfaceType::UPDATE,
            },
        ];
    if rider_change_bike {
        modules.push(TemplateModuleInfo {
            name: "RiderChangeContain".into(),
            module_tag: "WaypointBikeContain".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new(crate::contain_module_overrides::ContainModuleDataAdapter::new(
                crate::object::contain::rider_change_contain::RiderChangeContainModuleData::default(),
            )),
            interface_mask: ModuleInterfaceType::CONTAIN,
        });
    }
    let template = Arc::new(EntryTemplate { base, modules });
    let mut game = NativeMatch::with_source_template(290.0, container_template(), false, template);
    Object::admit_update_schedule_from_handle(&game.source, &mut game.scheduler).unwrap();
    let owner = Arc::clone(&game.source);
    game.operate(0, |world| {
        if rider_change_bike {
            world
                .set_object_position_handle(&owner, &Coord3D::new(30.0, 30.0, 0.0))
                .unwrap();
        } else {
            world
                .set_object_position(&mut owner.write().unwrap(), &Coord3D::new(30.0, 30.0, 0.0))
                .unwrap();
        }
    });
    let interface = ai(&owner);
    game.operate(0, |world| {
        let mut interface = interface.lock().unwrap();
        interface
            .execute_command_with_world(
                &AiCommandParams::new(AiCommandType::Idle, CommandSourceType::FromPlayer),
                world,
            )
            .unwrap();
        interface
            .execute_command_with_world(
                &AiCommandParams::new(AiCommandType::Busy, CommandSourceType::FromPlayer),
                world,
            )
            .unwrap();
        assert_eq!(
            interface.get_current_state_id(),
            Some(crate::modules::AIStateType::Busy as u32)
        );
    });
    game
}

fn proxy(
    owner: &Arc<RwLock<Object>>,
    name: &str,
) -> game_engine::common::thing::update_module::UpdateModulePtr {
    let mut entries = owner.read().unwrap().named_update_registrations(name);
    assert_eq!(entries.len(), 1, "one actual installed {name}");
    entries.pop().unwrap()
}

fn ai(owner: &Arc<RwLock<Object>>) -> Arc<std::sync::Mutex<dyn AIUpdateInterface>> {
    owner.read().unwrap().get_ai_update_interface().unwrap()
}


fn path_phase(game: &mut NativeMatch, frame: u32) {
    let owner = Arc::clone(&game.source);
    let interface = ai(&owner);
    game.operate_with_current(frame, Some(proxy(&owner, "AIUpdateInterface")), |world| {
        interface
            .lock()
            .unwrap()
            .update_locomotor_phase_with_world(world)
            .unwrap();
    });
}

fn physics_phase(game: &mut NativeMatch, frame: u32) {
    let owner = Arc::clone(&game.source);
    game.operate_with_current(frame, Some(proxy(&owner, "PhysicsBehavior")), |world| {
        world.update_physics_phase(&owner).unwrap();
    });
}

fn install_waypoints(game: &mut NativeMatch) {
    let mut map = crate::system::map_loader::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![0; 32 * 32];
    map.boundaries = vec![crate::common::ICoord2D::new(32, 32)];
    map.waypoints = [(9_801, 180.0), (9_802, 240.0)]
        .into_iter()
        .map(|(id, x)| crate::system::map_loader::MapWaypoint {
            id,
            name: format!("OwnedWaypoint{id}"),
            location: Coord3D::new(x, 30.0, 0.0),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        })
        .collect();
    map.waypoint_links = vec![(9_801, 9_802)];
    assert!(game.terrain.load_map_geometry(map).is_empty());
    game.pathfinder.rebuild_from_terrain(&game.terrain);
    assert!(game.terrain.waypoints().by_id(9_801).is_some());
    assert!(game.terrain.waypoints().by_id(9_802).is_some());
}



fn admit_source_group(game: &mut NativeMatch) {
    let mut group = crate::ai::AiGroup::new(71);
    group.add(game.source.read().unwrap().get_id());
    game.source
        .write()
        .unwrap()
        .enter_runtime_group(&group)
        .unwrap();
    game.groups.push(Arc::new(RwLock::new(group)));
}



pub(crate) fn other_turn_is_not_repeated_by_actual_physics_integration() {
    let mut game = new_game("OwnedTurnPhysics");
    let interface = ai(&game.source);
    {
        let mut interface = interface.lock().unwrap();
        interface
            .unit_ai_for_test()
            .unwrap()
            .install_native_path_for_test(&[
                Coord3D::new(30.0, 30.0, 0.0),
                Coord3D::new(150.0, 150.0, 0.0),
            ]);
        interface.set_desired_speed(crate::modules::FAST_AS_POSSIBLE);
        interface.set_locomotor_goal_position_on_path();
    }
    let ai_proxy = proxy(&game.source, "AIUpdateInterface");
    let ai_update = game
        .scheduler
        .next_owned_scheduled_update(1)
        .unwrap()
        .expect("actual due Initial AI heap entry");
    assert_eq!(
        ai_update.phase,
        game_engine::common::thing::update_module::SleepyUpdatePhase::Initial
    );
    assert!(Arc::ptr_eq(&ai_update.module, &ai_proxy));
    assert!(ai_update.should_process);
    game.operate_with_current(1, Some(Arc::clone(&ai_update.module)), |world| {
        interface
            .lock()
            .unwrap()
            .update_locomotor_phase_with_world(world)
            .unwrap();
    });
    // This bounded active-path body stays awake. It is not a complete AI tick.
    game.scheduler.finish_owned_scheduled_update(
        1,
        ai_update,
        game_engine::common::thing::update_module::UpdateSleepTime::None,
    );
    let angle = game.source.read().unwrap().get_orientation();
    assert!(
        (angle - 0.1).abs() < 1.0e-5,
        "authored rotation per logic frame: {angle}"
    );
    let physics_proxy = proxy(&game.source, "PhysicsBehavior");
    let update = game
        .scheduler
        .next_owned_scheduled_update(1)
        .unwrap()
        .expect("actual due Physics heap entry");
    assert_eq!(
        update.phase,
        game_engine::common::thing::update_module::SleepyUpdatePhase::Physics
    );
    assert!(Arc::ptr_eq(&update.module, &physics_proxy));
    game.operate_with_current(1, Some(Arc::clone(&update.module)), |world| {
        world.run_scheduled_physics_update(update).unwrap();
    });
    assert_eq!(
        game.scheduler.sleepy_entry_for(&physics_proxy),
        Some((1, 2))
    );
    assert!((game.source.read().unwrap().get_orientation() - angle).abs() < 1.0e-5);
}





/// hq-2qedt.58 / CPP ActiveBody.cpp:376-385: KillPilot on a moving
/// RiderChangeContain bike scores and kills the bike (no unmanning).
#[test]
fn kill_pilot_destroys_moving_rider_change_bike_on_owned_path() {
    if game_engine::common::common_services::try_common_services().is_none() {
        game_engine::common::common_services::install_common_services(Arc::new(
            game_engine::common::common_services::CommonServices::new(),
        ));
    }
    if crate::system::engine_stores::try_active_services().is_none() {
        crate::system::engine_stores::install_active(crate::system::engine_stores::new_for_world());
    }
    let mut game = new_game_with("OwnedKillPilotBike", true);
    install_waypoints(&mut game);
    let peer = new_game_with("OwnedKillPilotBikePeer", true);
    let interface = ai(&game.source);
    let mut command =
        AiCommandParams::new(AiCommandType::FollowWaypointPath, CommandSourceType::FromPlayer);
    command.waypoint = Some(9_801);
    game.operate(0, |world| {
        let mut interface = interface.lock().unwrap();
        interface
            .execute_command_with_world(
                &AiCommandParams::new(AiCommandType::Idle, CommandSourceType::FromAI),
                world,
            )
            .unwrap();
        interface.execute_command_with_world(&command, world).unwrap();
    });
    let mut moving_frame = None;
    for frame in 1..60 {
        game.operate(frame, |world| world.process_enter_path_queue(10).unwrap());
        if interface.lock().unwrap().is_moving() {
            moving_frame = Some(frame);
            break;
        }
    }
    let frame = moving_frame.expect("real waypoint motion must move the bike");
    let owner = Arc::clone(&game.source);
    let mut damage = crate::damage::DamageInfo::default();
    damage.input.source_id = game.target.read().unwrap().get_id();
    damage.input.damage_type = crate::damage::DamageType::KillPilot;
    damage.input.amount = 50.0;
    let dealt = game.operate(frame, |world| world.attempt_damage_owned(&owner, &mut damage));
    assert!(dealt.is_ok(), "moving bike KillPilot admitted: {dealt:?}");
    let bike = owner.read().unwrap();
    assert!(bike.is_effectively_dead(), "C++ obj->kill() on moving bike");
    assert!(!bike.is_disabled_by_type(crate::common::DisabledType::DisabledUnmanned));
    drop(bike);
    assert!(!peer.source.read().unwrap().is_effectively_dead(), "same-ID peer untouched");
}

