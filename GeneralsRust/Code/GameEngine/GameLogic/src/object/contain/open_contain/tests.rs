use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Mutex;

use super::*;
use crate::common::{
    CommandSourceType, Coord3D, DefaultThingTemplate, LOGICFRAMES_PER_SECOND, UnsignedInt,
};
use crate::modules::{ContainModuleInterface, ExitDoorType};
use crate::object::registry::OBJECT_REGISTRY;
use game_engine::common::ini::INI;

/// C++ every OpenContain belongs to the engine that built its Object;
/// there is no "whatever world is current" lookup. A container no world
/// assembled resolves nothing, even while a published world holds the id.
#[test]
fn unbound_container_never_reads_the_published_world() {
    let _lock = crate::test_sync::lock();
    let published = test_object("UnboundProbeTarget", 92901);
    assert!(
        OBJECT_REGISTRY.get_object(92901).is_some(),
        "published world holds the id"
    );
    let contain = OpenContain::new(
        Weak::new(),
        ModuleDataHandle::new(
            crate::contain_module_overrides::ContainModuleDataAdapter::new(
                OpenContainModuleData::default(),
            ),
        ),
    )
    .expect("contain");
    assert!(contain.objects().get_object(92901).is_none());
    assert!(contain.players().is_none());
    assert!(contain.find_world_team(1).is_none());
    assert_eq!(contain.logic_frame(), 0);
    assert_eq!(contain.world_tunnel_capacity(), 0);
    assert!(contain.destroy_world_object(92901).is_err());
    assert!(
        OBJECT_REGISTRY.get_object(92901).is_some(),
        "published object untouched"
    );
    OBJECT_REGISTRY.unregister_object(92901);
    drop(published);
}

/// An INFANTRY rider: C++ `isAnyKindOf(AllowInsideKindOf)` rejects a
/// kindless entrant (OpenContain.cpp:862).
fn test_infantry(name: &str, id: ObjectID) -> Arc<RwLock<Object>> {
    let mut template = DefaultThingTemplate::new(name.to_string());
    template.add_kind_of(crate::common::KindOf::Infantry);
    Object::new_with_id(
        Arc::new(template),
        id,
        crate::common::ObjectStatusMaskType::none(),
        None,
    )
    .expect("test infantry")
}

fn test_object(name: &str, id: ObjectID) -> Arc<RwLock<Object>> {
    Object::new_with_id(
        Arc::new(DefaultThingTemplate::new(name.to_string())),
        id,
        crate::common::ObjectStatusMaskType::none(),
        None,
    )
    .expect("test object")
}

#[test]
fn test_open_contain_creation() {
    let module_data = OpenContainModuleData {
        contain_max: 5,
        passengers_allowed_to_fire: true,
        ..Default::default()
    };

    assert_eq!(module_data.contain_max, 5);
    assert_eq!(module_data.passengers_allowed_to_fire, true);
}

#[test]
fn test_contain_max_unknown() {
    assert_eq!(CONTAIN_MAX_UNKNOWN, -1);
}

#[test]
fn parse_door_open_time_uses_the_cpp_unsigned_millisecond_prefix() {
    let mut data = OpenContainModuleData::default();
    let mut ini = INI::new();

    super::module_data::parse_door_open_time(&mut ini, &mut data, &["1500ms"]).expect("duration");
    assert_eq!(data.door_open_time, 45);

    super::module_data::parse_door_open_time(&mut ini, &mut data, &["1.5s"]).expect("duration");
    assert_eq!(data.door_open_time, 1);
}

#[test]
fn map_load_state_rebuilds_contained_objects_in_post_process_like_cpp() {
    let _lock = crate::test_sync::lock();
    let owner = test_object("OpenContainLoadOwner", 92001);
    let child = test_object("OpenContainLoadChild", 92002);
    let mut state = HashMap::new();
    state.insert(
        "contained_objects".to_string(),
        92002_u32.to_le_bytes().to_vec(),
    );
    let mut contain = crate::object::contain::bound_to_test_world(
        OpenContain::new(
            Arc::downgrade(&owner),
            ModuleDataHandle::new(
                crate::contain_module_overrides::ContainModuleDataAdapter::new(
                    OpenContainModuleData {
                        contain_max: 1,
                        ..Default::default()
                    },
                ),
            ),
        )
        .expect("contain"),
    );

    contain.load_state(&state).expect("load state");

    assert_eq!(contain.xfer_contain_id_list, vec![92002]);
    assert!(contain.contained_object_ids.is_empty());

    contain.load_post_process().expect("load post process");

    assert_eq!(contain.xfer_contain_id_list, Vec::<ObjectID>::new());
    assert_eq!(contain.contained_object_ids, vec![92002]);
    assert_eq!(
        child.read().expect("child read").get_contained_by(),
        Some(92001)
    );

    OBJECT_REGISTRY.unregister_object(92001);
    OBJECT_REGISTRY.unregister_object(92002);
}

#[test]
fn kill_all_contained_unlinks_without_world_readd_or_center_teleport_like_cpp() {
    let _lock = crate::test_sync::lock();
    let owner_id = 92911;
    let rider_id = 92912;
    let owner = test_object("KillAllContainOwner", owner_id);
    let rider = test_infantry("KillAllContainRider", rider_id);
    owner
        .write()
        .expect("owner write")
        .set_position(&Coord3D::new(10.0, 0.0, 0.0))
        .expect("owner pos");
    rider
        .write()
        .expect("rider write")
        .set_position(&Coord3D::new(33.0, 4.0, 0.0))
        .expect("rider pos");
    let mut contain = crate::object::contain::bound_to_test_world(
        OpenContain::new(
            Arc::downgrade(&owner),
            ModuleDataHandle::new(
                crate::contain_module_overrides::ContainModuleDataAdapter::new(
                    OpenContainModuleData::default(),
                ),
            ),
        )
        .expect("contain"),
    );
    contain.add_to_contain(rider_id).expect("admit rider");
    rider
        .write()
        .expect("rider write")
        .set_position(&Coord3D::new(33.0, 4.0, 0.0))
        .expect("firepoint pos");

    contain.kill_all_contained().expect("kill all contained");

    assert_eq!(contain.get_contain_count(), 0);
    let rider = rider.read().expect("rider read");
    assert_eq!(rider.get_contained_by(), None);
    assert!(
        rider.is_effectively_dead(),
        "rider receives the kill callback"
    );
    assert_eq!(
        *rider.get_position(),
        Coord3D::new(33.0, 4.0, 0.0),
        "C++ killAllContained never routes through removeFromContain's world re-add/center teleport"
    );
    drop(rider);
    OBJECT_REGISTRY.unregister_object(owner_id);
    OBJECT_REGISTRY.unregister_object(rider_id);
}

#[test]
fn contain_interface_routes_rally_point_to_open_contain() {
    let mut contain = crate::object::contain::bound_to_test_world(
        OpenContain::new(
            Weak::new(),
            ModuleDataHandle::new(
                crate::contain_module_overrides::ContainModuleDataAdapter::new(
                    OpenContainModuleData::default(),
                ),
            ),
        )
        .expect("contain"),
    );
    let rally = Coord3D::new(11.0, 22.0, 33.0);

    ContainModuleInterface::set_rally_point(&mut contain, rally);

    assert_eq!(
        ContainModuleInterface::get_rally_point(&contain),
        Some(rally)
    );
}

#[test]
fn exit_bone_names_cycle_numbered_paths_like_cpp() {
    let data = OpenContainModuleData {
        number_of_exit_paths: 3,
        ..OpenContainModuleData::default()
    };
    let mut contain = crate::object::contain::bound_to_test_world(
        OpenContain::new(
            Weak::new(),
            ModuleDataHandle::new(
                crate::contain_module_overrides::ContainModuleDataAdapter::new(data),
            ),
        )
        .expect("contain"),
    );

    let (start_1, end_1) = contain.exit_bone_names_for_next_path();
    let (start_2, end_2) = contain.exit_bone_names_for_next_path();
    let (start_3, end_3) = contain.exit_bone_names_for_next_path();
    let (start_4, end_4) = contain.exit_bone_names_for_next_path();

    assert_eq!(
        (start_1.as_str(), end_1.as_str()),
        ("ExitStart01", "ExitEnd01")
    );
    assert_eq!(
        (start_2.as_str(), end_2.as_str()),
        ("ExitStart02", "ExitEnd02")
    );
    assert_eq!(
        (start_3.as_str(), end_3.as_str()),
        ("ExitStart03", "ExitEnd03")
    );
    assert_eq!(
        (start_4.as_str(), end_4.as_str()),
        ("ExitStart01", "ExitEnd01")
    );
    assert_eq!(contain.exit_path_cursor.saved(), 2);
}

#[test]
fn airborne_container_exit_keeps_bone_altitude_like_cpp() {
    let _lock = crate::test_sync::lock();

    // Flat terrain at height 0 so any ground-flattening is observable.
    let mut map_data = crate::system::map_loader::MapData::new();
    map_data.width = 2;
    map_data.height = 2;
    map_data.heightmap = vec![0, 0, 0, 0];
    crate::terrain::get_terrain_logic()
        .write()
        .expect("terrain write")
        .load_map_data(map_data);

    let owner = test_object("AirborneTransport", 92005);
    let _ = owner
        .write()
        .expect("owner write")
        .set_position(&Coord3D::new(10.0, 10.0, 100.0));
    let rider = test_infantry("AirborneRider", 92006);

    let mut contain = crate::object::contain::bound_to_test_world(
        OpenContain::new(
            Arc::downgrade(&owner),
            ModuleDataHandle::new(
                crate::contain_module_overrides::ContainModuleDataAdapter::new(
                    OpenContainModuleData::default(),
                ),
            ),
        )
        .expect("airborne contain"),
    );
    ContainModuleInterface::contain_object(&mut contain, 92006).expect("contain rider");

    // C++ OpenContain::exitObjectInAHurry (OpenContain.cpp:1076-1086)
    // reads the ExitStart/ExitEnd bone positions verbatim and only sets
    // the layer: airborne exits stay airborne instead of snapping to the
    // terrain height.
    contain
        .exit_object_in_a_hurry(92006)
        .expect("hurry exit rider");

    let rider_z = rider.read().expect("rider read").get_position().z;
    assert!(
        (rider_z - 100.0).abs() < 0.01,
        "C++ keeps airborne exits airborne; rider z was {rider_z}"
    );

    crate::terrain::get_terrain_logic()
        .write()
        .expect("terrain write")
        .reset();
    OBJECT_REGISTRY.unregister_object(92005);
    OBJECT_REGISTRY.unregister_object(92006);
}

// These callbacks witness the OpenContain.cpp:994-1020 / 1099-1114
// sequence. They do not stand in for a registered UnitAI runtime.
#[derive(Debug, PartialEq)]
enum DoorExitCall {
    Ignore(Option<ObjectID>),
    Collision(UnsignedInt),
    Adjust(Coord3D, bool),
    Follow(Vec<Coord3D>, Option<ObjectID>, bool),
    Quick(Vec<Coord3D>, bool),
    Goal(Coord3D, bool),
}

#[derive(Debug)]
struct DoorExitAi {
    owner: Arc<RwLock<Object>>,
    rider: Arc<RwLock<Object>>,
    physics: crate::object::PhysicsInterfaceHandle,
    calls: Vec<DoorExitCall>,
    adjustment: Coord3D,
}

impl DoorExitAi {
    fn allow_to_fall_at_callback(&self) -> bool {
        drop(
            self.owner
                .try_write()
                .expect("exit callback must release owner Object borrow"),
        );
        drop(
            self.rider
                .try_write()
                .expect("exit callback must release rider Object borrow"),
        );
        self.physics
            .try_access()
            .expect("canonical physics borrow must end before the AI callback")
            .get_allow_to_fall()
    }
}

impl crate::modules::AIUpdateInterface for DoorExitAi {
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn is_moving(&self) -> bool {
        false
    }
    fn is_idle(&self) -> bool {
        true
    }
    fn set_movement_target(&mut self, _target: &Coord3D) -> Result<(), String> {
        Ok(())
    }
    fn ignore_obstacle(
        &mut self,
        obj_id: Option<ObjectID>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.allow_to_fall_at_callback();
        self.calls.push(DoorExitCall::Ignore(obj_id));
        Ok(())
    }
    fn set_ignore_collision_time(&mut self, duration_frames: UnsignedInt) {
        self.allow_to_fall_at_callback();
        self.calls.push(DoorExitCall::Collision(duration_frames));
    }
    fn adjust_destination(&mut self, goal: &mut Coord3D) -> bool {
        let allow = self.allow_to_fall_at_callback();
        self.calls.push(DoorExitCall::Adjust(*goal, allow));
        *goal += self.adjustment;
        true
    }
    fn execute_command(
        &mut self,
        command: &crate::ai::AiCommandParams,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        assert_eq!(command.cmd, crate::ai::AiCommandType::FollowPath);
        assert_eq!(command.cmd_source, CommandSourceType::FromAi);
        let allow = self.allow_to_fall_at_callback();
        self.calls.push(DoorExitCall::Follow(
            command.coords.clone(),
            command.obj,
            allow,
        ));
        Ok(())
    }
    fn do_quick_exit(&mut self, path: &[Coord3D]) {
        let allow = self.allow_to_fall_at_callback();
        self.calls.push(DoorExitCall::Quick(path.to_vec(), allow));
    }
    fn update_goal_position(
        &mut self,
        goal: &Coord3D,
        _layer: crate::common::PathfindLayerEnum,
    ) -> Result<(), String> {
        let allow = self.allow_to_fall_at_callback();
        self.calls.push(DoorExitCall::Goal(*goal, allow));
        Ok(())
    }
}

fn witness_door_exit_callbacks(hurry: bool, owner_id: ObjectID, rider_id: ObjectID) {
    let owner = test_object("DoorExitTransport", owner_id);
    let rider = test_infantry("DoorExitRider", rider_id);
    let original_end = Coord3D::new(10.0, 20.0, 100.0);
    owner
        .write()
        .expect("owner write")
        .set_position(&original_end)
        .expect("owner position");
    let adjustment = Coord3D::new(3.0, 4.0, 5.0);
    let adjusted_end = original_end + adjustment;
    let rally = Coord3D::new(80.0, 90.0, 140.0);
    // Install the owned physics module to detect a retained ModuleEntry
    // borrow. The AI is deliberately only a callback-order witness.
    let data = ModuleDataHandle::new(
        crate::object::behavior::physics_update::PhysicsBehaviorModuleData::default(),
    );
    let update = crate::object::behavior::physics_update::PhysicsBehaviorUpdate::new(
        Arc::clone(&rider),
        data.clone(),
    )
    .expect("physics update");
    let module = crate::contain_module_overrides::ActiveBehaviorModule::new(
        "PhysicsBehavior",
        data.clone(),
        update,
    );
    let physics = {
        let mut rider = rider.write().expect("rider write");
        rider.install_module_for_test(
            "PhysicsBehavior",
            Box::new(module),
            data,
            game_engine::common::thing::module::ModuleInterfaceType::UPDATE,
        );
        crate::object::PhysicsInterfaceHandle::from_module(
            rider
                .module_by_name(&crate::common::AsciiString::from("PhysicsBehavior"))
                .expect("installed physics"),
        )
    };
    physics.access().expect("physics").set_allow_to_fall(true);
    let ai = Arc::new(Mutex::new(DoorExitAi {
        owner: Arc::clone(&owner),
        rider: Arc::clone(&rider),
        physics: physics.clone(),
        calls: Vec::new(),
        adjustment,
    }));
    {
        let mut rider_guard = rider.write().expect("rider write");
        rider_guard.set_physics(Some(physics.clone()));
        rider_guard.set_ai_update_interface(Some(ai.clone()));
    }

    let mut contain = crate::object::contain::bound_to_test_world(
        OpenContain::new(
            Arc::downgrade(&owner),
            ModuleDataHandle::new(
                crate::contain_module_overrides::ContainModuleDataAdapter::new(
                    OpenContainModuleData::default(),
                ),
            ),
        )
        .expect("door contain"),
    );
    contain.set_rally_point(rally);
    ContainModuleInterface::contain_object(&mut contain, rider_id).expect("contain rider");
    if hurry {
        contain
            .exit_object_in_a_hurry(rider_id)
            .expect("hurry exit");
    } else {
        contain
            .exit_object_via_door(rider_id, ExitDoorType::Door1)
            .expect("exit via door");
    }

    // C++ clears fall only around normal FollowPath + updateGoal. Hurry
    // retains it and pushes the original endpoint before adjustment.
    let expected = if hurry {
        vec![
            DoorExitCall::Ignore(None),
            DoorExitCall::Collision(LOGICFRAMES_PER_SECOND as UnsignedInt),
            DoorExitCall::Adjust(original_end, true),
            DoorExitCall::Quick(vec![original_end, adjusted_end, rally], true),
            DoorExitCall::Goal(adjusted_end, true),
        ]
    } else {
        vec![
            DoorExitCall::Ignore(None),
            DoorExitCall::Collision(LOGICFRAMES_PER_SECOND as UnsignedInt),
            DoorExitCall::Adjust(original_end, true),
            DoorExitCall::Follow(
                vec![adjusted_end, adjusted_end, rally],
                Some(owner_id),
                false,
            ),
            DoorExitCall::Goal(adjusted_end, false),
        ]
    };
    assert_eq!(
        ai.lock().expect("AI receiver").calls,
        expected,
        "C++ exit callback ordering"
    );
    assert!(
        physics.access().expect("physics").get_allow_to_fall(),
        "C++ preserves the pre-exit fall flag"
    );
    assert_eq!(contain.get_contain_count(), 0);
    assert_eq!(rider.read().expect("rider").get_contained_by(), None);

    // Same-thread physics guard: pause must not lock again or clobber it.
    {
        let held = physics.access().expect("hold physics");
        assert!(super::exit::pause_allow_to_fall(&physics).is_none());
        assert!(held.get_allow_to_fall());
    }
    assert_eq!(super::exit::pause_allow_to_fall(&physics), Some(true));
    assert!(!physics.access().expect("physics").get_allow_to_fall());
    super::exit::restore_allow_to_fall(&physics, true);
    assert!(physics.access().expect("physics").get_allow_to_fall());

    OBJECT_REGISTRY.unregister_object(owner_id);
    OBJECT_REGISTRY.unregister_object(rider_id);
}

#[test]
fn exit_object_via_door_pauses_allow_to_fall_without_relock() {
    let _lock = crate::test_sync::lock();
    witness_door_exit_callbacks(false, 93011, 93012);
}

#[test]
fn exit_object_in_a_hurry_matches_cpp_callback_order_and_endpoints() {
    let _lock = crate::test_sync::lock();
    witness_door_exit_callbacks(true, 93013, 93014);
}
