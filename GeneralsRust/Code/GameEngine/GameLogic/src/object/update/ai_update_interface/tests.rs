use super::*;
use crate::ai::states::AIStateType;
use crate::common::KindOf;
use crate::helpers::TheGameLogic;
use crate::locomotor::{SURFACE_AIR, SURFACE_GROUND, SURFACE_WATER};
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;
use crate::weapon::WeaponSlotType;
use generals_sim::pathfinding::PathfindCellType;
use std::io::Cursor;

struct RegisteredObjectCleanup(ObjectID);

impl Drop for RegisteredObjectCleanup {
    fn drop(&mut self) {
        OBJECT_REGISTRY.unregister_object(self.0);
    }
}

/// C++ AIUpdate runs after terrain classification and Pathfinder::newMap.
/// Preserve the ambient classic map so these fixtures cannot initialize a
/// later test accidentally or erase its queued/occupied cells.
struct InitializedPathfinder {
    pathfinder: Arc<RwLock<crate::ai::Pathfinder>>,
    previous: Option<crate::ai::Pathfinder>,
}

impl InitializedPathfinder {
    fn new() -> Self {
        let mut map = crate::system::map_loader::MapData::new();
        map.width = 32;
        map.height = 32;
        map.heightmap = vec![0; 32 * 32];
        // C++ getMaximumPathfindExtent uses authored boundaries, not the
        // heightmap dimensions. Without this the fixture is a 1-cell map.
        map.boundaries.push(ICoord2D::new(32, 32));
        let mut terrain = crate::terrain::TerrainLogic::new();
        terrain.load_map_data(map);
        assert_eq!(
            terrain.get_maximum_pathfind_extent().hi,
            Coord3D::new(320.0, 320.0, 0.0),
        );
        let mut initialized = crate::ai::Pathfinder::new();
        initialized.rebuild_from_terrain(&terrain);
        assert!(initialized.valid_movement_position_for_surfaces(
            SURFACE_GROUND,
            false,
            &Coord3D::new(99.0, 99.0, 0.0),
            None,
        ));
        let pathfinder = crate::ai::the_ai().read().unwrap().pathfinder().unwrap();
        let previous = std::mem::replace(&mut *pathfinder.write().unwrap(), initialized);
        Self {
            pathfinder,
            previous: Some(previous),
        }
    }
}

impl Drop for InitializedPathfinder {
    fn drop(&mut self) {
        if let Some(previous) = self.previous.take() {
            *self.pathfinder.write().unwrap() = previous;
        }
    }
}

fn ground_path_ai(owner_id: ObjectID) -> AIUpdateInterface {
    // Author the movement capability explicitly; an INI set name alone
    // does not provide surfaces for the C++ pathfinding services.
    const NAME: &str = "AIUpdateGroundPathFixture";
    let store = Arc::new(crate::locomotor::LocomotorStore::new());
    store.register_template(crate::locomotor::LocomotorTemplate::new_wheeled(
        NAME.to_string(),
    ));
    let mut data = AIUpdateModuleData::default();
    data.add_locomotor_set_entry(LocomotorSetType::Normal, NAME.into());
    let mut ai = AIUpdateInterface::new_for_object(ModuleDataHandle::new(data), owner_id);
    ai.bind_locomotor_store(store);
    ai
}

struct PathfinderCellCleanup(Coord3D);

impl Drop for PathfinderCellCleanup {
    fn drop(&mut self) {
        let ai_store = crate::ai::the_ai();
        let Some(pathfinder) = ai_store.read().ok().and_then(|ai| ai.pathfinder()) else {
            return;
        };
        if let Ok(mut pathfinder) = pathfinder.write() {
            pathfinder.set_cell_type_for_test(&self.0, PathfindCellType::Clear);
        };
    }
}

/// The fixture engine's catalog: only the generic movement classes these
/// cases author (C++ each AIUpdate reads its own engine's TheLocomotorStore).
fn stub_locomotor_store() -> Arc<crate::locomotor::LocomotorStore> {
    use crate::locomotor::LocomotorTemplate as Template;
    let store = Arc::new(crate::locomotor::LocomotorStore::new());
    for template in [
        Template::new_wheeled("Wheeled".to_string()),
        Template::new_tracked("Tracked".to_string()),
        Template::new_hover("Hover".to_string()),
        Template::new_thrust("Thrust".to_string()),
    ] {
        store.register_template(template);
    }
    store
}

fn with_stub_locomotors(mut ai: AIUpdateInterface) -> AIUpdateInterface {
    ai.bind_locomotor_store(stub_locomotor_store());
    ai
}

fn ai_update() -> AIUpdateInterface {
    with_stub_locomotors(AIUpdateInterface::new(ModuleDataHandle::new(
        AIUpdateModuleData::default(),
    )))
}

fn ai_update_with_locomotors() -> AIUpdateInterface {
    let mut data = AIUpdateModuleData::default();
    data.add_locomotor_set_entry(LocomotorSetType::Normal, "Wheeled".into());
    data.add_locomotor_set_entry(LocomotorSetType::NormalUpgraded, "Tracked".into());
    with_stub_locomotors(AIUpdateInterface::new(ModuleDataHandle::new(data)))
}

fn ai_update_with_air_locomotor() -> AIUpdateInterface {
    let mut data = AIUpdateModuleData::default();
    data.add_locomotor_set_entry(LocomotorSetType::Supersonic, "Thrust".into());
    with_stub_locomotors(AIUpdateInterface::new(ModuleDataHandle::new(data)))
}

#[test]
fn new_for_object_records_owner_for_wake_up_now_like_cpp() {
    let ai =
        AIUpdateInterface::new_for_object(ModuleDataHandle::new(AIUpdateModuleData::default()), 42);

    assert_eq!(ai.owner_object_id, 42);
}

#[test]
fn wake_up_now_noops_while_in_update_like_cpp() {
    let mut ai =
        AIUpdateInterface::new_for_object(ModuleDataHandle::new(AIUpdateModuleData::default()), 42);
    ai.is_in_update = true;

    ai.wake_up_now();

    assert_eq!(ai.owner_object_id, 42);
}

#[derive(Debug)]
struct RecordingAi {
    calls: u32,
}

impl crate::modules::AIUpdateInterface for RecordingAi {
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
}

#[derive(Debug, Default)]
struct CollisionAi {
    moving: bool,
    ground: bool,
    dead: bool,
    path_destination: Option<Coord3D>,
    frames_blocked: u32,
    state: Option<u32>,
}

impl crate::modules::AIUpdateInterface for CollisionAi {
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn is_moving(&self) -> bool {
        self.moving
    }

    fn is_idle(&self) -> bool {
        !self.moving
    }

    fn set_movement_target(&mut self, _target: &Coord3D) -> Result<(), String> {
        Ok(())
    }

    fn is_doing_ground_movement(&self) -> bool {
        self.ground
    }

    fn is_ai_in_dead_state(&self) -> bool {
        self.dead
    }

    fn get_path_destination(&self) -> Option<Coord3D> {
        self.path_destination
    }

    fn get_num_frames_blocked(&self) -> u32 {
        self.frames_blocked
    }

    fn get_current_state_id(&self) -> Option<u32> {
        self.state
    }
}

fn register_collision_object(
    id: ObjectID,
    position: Coord3D,
    orientation: Real,
    ai: Option<CollisionAi>,
) -> (Arc<RwLock<Object>>, RegisteredObjectCleanup) {
    let object = Arc::new(RwLock::new(Object::new_test(id, 100.0)));
    {
        let mut object_guard = object.write().unwrap();
        object_guard.set_position(&position).unwrap();
        object_guard.set_orientation(orientation).unwrap();
        if let Some(ai) = ai {
            let ai: Arc<Mutex<dyn crate::modules::AIUpdateInterface>> = Arc::new(Mutex::new(ai));
            object_guard.set_ai_update_interface(Some(ai));
        }
    }
    OBJECT_REGISTRY.register_object(id, &object);
    (object, RegisteredObjectCleanup(id))
}

fn add_primary_weapon(object: &mut Object, range: Real) {
    let mut weapon_template =
        crate::weapon::WeaponTemplate::new(format!("AIUpdateTestWeapon{}", object.get_id()));
    weapon_template.attack_range = range;
    weapon_template.minimum_attack_range = 0.0;

    let mut template_set = crate::weapon::WeaponTemplateSet::new();
    template_set.set_weapon_template(WeaponSlotType::Primary, Arc::new(weapon_template));
    object.weapon_set.add_weapon_template_set(template_set);
    object.refresh_weapon_set().unwrap();
}

#[test]
fn set_queue_for_path_time_stores_absolute_frame() {
    let mut ai = ai_update();
    let now = TheGameLogic::get_frame();

    ai.set_queue_for_path_time(LOGICFRAMES_PER_SECOND);

    assert_eq!(
        ai.get_queue_for_path_frame(),
        now.saturating_add(LOGICFRAMES_PER_SECOND)
    );
    assert!(ai.is_waiting_for_path());
}

#[test]
fn request_path_uses_cpp_repath_delay_when_path_is_fresh() {
    if !legacy_ai_fixture_child(concat!(
        module_path!(),
        "::request_path_uses_cpp_repath_delay_when_path_is_fresh"
    )) {
        return;
    }
    crate::system::game_logic::lock_game_logic()
        .unwrap()
        .set_current_frame(10);
    let mut ai = ai_update();
    ai.path_timestamp = TheGameLogic::get_frame();
    ai.path = Some(vec![
        Coord3D::new(1.0, 0.0, 0.0),
        Coord3D::new(2.0, 0.0, 0.0),
    ]);
    ai.is_blocked = true;
    ai.is_blocked_and_stuck = true;

    ai.request_path(Coord3D::new(64.0, 32.0, 0.0), true);

    assert_eq!(ai.requested_destination, Coord3D::new(64.0, 32.0, 0.0));
    assert!(ai.is_final_goal);
    assert!(!ai.is_attack_path);
    assert_eq!(
        ai.get_queue_for_path_frame(),
        TheGameLogic::get_frame().saturating_add(LOGICFRAMES_PER_SECOND)
    );
    assert_eq!(ai.blocked_frames, 0);
    assert!(!ai.is_blocked);
    assert!(!ai.is_blocked_and_stuck);
    assert_eq!(
        ai.ignore_collisions_until,
        TheGameLogic::get_frame().saturating_add(LOGICFRAMES_PER_SECOND * 2)
    );
}

#[test]
fn request_attack_approach_and_safe_paths_match_cpp_flags() {
    let mut ai = ai_update();

    ai.request_attack_path(123, Coord3D::new(10.0, 20.0, 0.0));
    assert_eq!(ai.requested_victim_id, 123);
    assert_eq!(ai.requested_destination, Coord3D::new(10.0, 20.0, 0.0));
    assert!(ai.is_attack_path);
    assert!(!ai.is_approach_path);
    assert!(!ai.is_safe_path);
    assert!(ai.is_waiting_for_path());

    ai.request_approach_path(Coord3D::new(30.0, 40.0, 0.0));
    assert_eq!(ai.requested_victim_id, INVALID_ID);
    assert!(ai.is_final_goal);
    assert!(!ai.is_attack_path);
    assert!(ai.is_approach_path);
    assert!(!ai.is_safe_path);

    ai.request_safe_path(456);
    assert_eq!(ai.repulsor1, 456);
    assert_eq!(ai.requested_victim_id, INVALID_ID);
    assert!(!ai.is_final_goal);
    assert!(!ai.is_attack_path);
    assert!(!ai.is_approach_path);
    assert!(ai.is_safe_path);
}

#[test]
fn set_locomotor_goal_position_on_path_without_path_still_sets_position_on_path_like_cpp() {
    let mut ai = ai_update();
    ai.path = None;
    ai.locomotor_goal_data = Coord3D::new(4.0, 5.0, 6.0);

    ai.set_locomotor_goal_position_on_path();

    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::PositionOnPath);
    assert_eq!(ai.locomotor_goal_data, Coord3D::ZERO);
}

#[test]
fn set_locomotor_goal_orientation_preserves_existing_y_z_like_cpp() {
    let mut ai = ai_update();
    ai.locomotor_goal_data = Coord3D::new(1.0, 2.0, 3.0);

    ai.set_locomotor_goal_orientation(45.0);

    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::Angle);
    assert_eq!(ai.locomotor_goal_data, Coord3D::new(45.0, 2.0, 3.0));
}

#[test]
fn set_locomotor_goal_none_preserves_goal_data_like_cpp() {
    let mut ai = ai_update();
    ai.locomotor_goal_data = Coord3D::new(7.0, 8.0, 9.0);

    ai.set_locomotor_goal_none();

    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::None);
    assert_eq!(ai.locomotor_goal_data, Coord3D::new(7.0, 8.0, 9.0));
}

#[test]
fn compute_and_destroy_path_update_cpp_state() {
    let mut map = crate::system::map_loader::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![0; 32 * 32];
    map.boundaries.push(ICoord2D::new(32, 32));
    let mut terrain = crate::terrain::TerrainLogic::new();
    terrain.load_map_geometry(map);
    let mut pathfinder = crate::ai::Pathfinder::new();
    pathfinder.rebuild_from_terrain(&terrain);
    let locomotor = crate::locomotor::LocomotorTemplate::new_wheeled("OwnedComputePath".into());
    let mut data = AIUpdateModuleData::default();
    data.add_locomotor_set_entry(LocomotorSetType::Normal, "OwnedComputePath".into());
    let mut ai = AIUpdateInterface::new_for_object(ModuleDataHandle::new(data), 7401);
    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));
    let frame = 70;
    ai.set_final_position(Coord3D::new(1.0, 2.0, 0.0));
    ai.is_blocked = true;
    ai.is_blocked_and_stuck = true;
    ai.retry_path = true;
    ai.set_queue_for_path_time_at(frame, LOGICFRAMES_PER_SECOND);
    assert_eq!(
        ai.get_queue_for_path_frame(),
        frame + LOGICFRAMES_PER_SECOND
    );

    assert!(ai.compute_path_with_pathfinder_at(
        Coord3D::new(8.0, 9.0, 0.0),
        &mut pathfinder,
        frame,
        locomotor.surfaces,
        false
    ));
    assert!(ai.get_path().is_some());
    assert_eq!(ai.get_path_timestamp(), frame);
    assert!(!ai.is_blocked);
    assert!(!ai.is_blocked_and_stuck);
    assert!(!ai.retry_path);
    assert_eq!(ai.get_queue_for_path_frame(), 0);
    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::PositionOnPath);
    assert_eq!(ai.locomotor_goal_data, Coord3D::ZERO);

    ai.is_attack_path = true;
    ai.waiting_for_path = true;
    ai.set_locomotor_goal_position_explicit(Coord3D::new(2.0, 3.0, 0.0));
    ai.destroy_path();

    assert!(ai.get_path().is_none());
    assert!(!ai.is_waiting_for_path());
    assert!(!ai.is_attack_path);
    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::None);
}

#[test]
fn compute_path_destroys_stale_non_stuck_path_before_failure_like_cpp() {
    let mut ai = ai_update();
    ai.path = Some(vec![
        Coord3D::new(2.0, 3.0, 0.0),
        Coord3D::new(4.0, 5.0, 0.0),
    ]);
    ai.waiting_for_path = true;
    ai.is_attack_path = true;
    ai.retry_path = true;

    assert!(!ai.compute_path(Coord3D::new(8.0, 9.0, 0.0)));

    assert!(ai.get_path().is_none());
    assert!(!ai.is_waiting_for_path());
    assert!(!ai.is_attack_path);
    assert!(!ai.retry_path);
    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::None);
}

#[test]
fn compute_path_failure_records_attempt_and_clears_stuck_state_like_cpp() {
    let mut ai = ai_update();
    ai.blocked_frames = 42;
    ai.is_blocked = true;
    ai.is_blocked_and_stuck = true;

    assert!(!ai.compute_path(Coord3D::new(8.0, 9.0, 0.0)));

    assert_eq!(ai.get_path_timestamp(), TheGameLogic::get_frame());
    assert_eq!(ai.blocked_frames, 0);
    assert!(ai.is_blocked);
    assert!(!ai.is_blocked_and_stuck);
    assert!(ai.get_path().is_none());
}

#[test]
fn request_path_computes_airborne_quick_path_like_cpp() {
    let mut ai = ai_update();
    ai.set_final_position(Coord3D::new(4.0, 5.0, 1.0));
    ai.cur_locomotor_set = LocomotorSetType::Supersonic;
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = SURFACE_AIR;
    ai.is_blocked = true;
    ai.is_blocked_and_stuck = true;

    ai.request_path(Coord3D::new(20.0, 30.0, 9.0), true);

    assert!(!ai.is_waiting_for_path());
    assert_eq!(ai.get_queue_for_path_frame(), 0);
    assert!(!ai.is_blocked);
    assert!(!ai.is_blocked_and_stuck);
    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::PositionOnPath);
    assert_eq!(
        ai.get_path().as_ref().unwrap().as_slice(),
        &[Coord3D::new(4.0, 5.0, 9.0), Coord3D::new(20.0, 30.0, 9.0)]
    );
}

#[test]
fn quick_path_reuses_close_existing_destination_like_cpp() {
    let mut ai = ai_update();
    ai.set_final_position(Coord3D::new(1.0, 2.0, 0.0));
    ai.cur_locomotor_set = LocomotorSetType::Supersonic;
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = SURFACE_AIR;
    ai.path = Some(vec![
        Coord3D::new(1.0, 2.0, 3.0),
        Coord3D::new(9.0, 10.0, 11.0),
    ]);
    let old_timestamp = ai.get_path_timestamp();

    assert!(ai.compute_quick_path(Coord3D::new(9.2, 10.1, 11.0)));

    assert_eq!(ai.get_path().as_ref().unwrap().len(), 2);
    assert_eq!(ai.get_path_timestamp(), old_timestamp);
}

#[test]
fn quick_path_requires_air_surface_like_cpp() {
    let mut ai = ai_update();
    ai.cur_locomotor_set = LocomotorSetType::Supersonic;
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = 0;
    assert!(!ai.can_compute_quick_path());

    ai.cur_locomotor_surfaces = SURFACE_AIR;
    assert!(ai.can_compute_quick_path());
}

#[test]
fn quick_path_uses_locomotor_set_surfaces_like_cpp() {
    let mut ground_ai = ai_update_with_locomotors();
    assert!(ground_ai.choose_locomotor_set(LocomotorSetType::Normal));
    ground_ai.cur_locomotor_surfaces = SURFACE_AIR;
    assert!(!ground_ai.can_compute_quick_path());

    let mut air_ai = ai_update_with_air_locomotor();
    assert!(air_ai.choose_locomotor_set(LocomotorSetType::Supersonic));
    assert!(air_ai.can_compute_quick_path());
}

#[test]
fn is_doing_ground_movement_uses_current_locomotor_surfaces_like_cpp() {
    let mut ai = ai_update();

    ai.cur_locomotor_surfaces = SURFACE_GROUND;
    assert!(!ai.is_doing_ground_movement());

    ai.cur_locomotor_tag = 1;
    assert!(ai.is_doing_ground_movement());

    ai.cur_locomotor_surfaces = SURFACE_AIR;
    assert!(!ai.is_doing_ground_movement());

    ai.cur_locomotor_surfaces = SURFACE_GROUND | SURFACE_AIR;
    assert!(!ai.is_doing_ground_movement());
}

#[test]
fn is_doing_ground_movement_air_only_set_wins_over_stale_current_locomotor_like_cpp() {
    let mut ai = ai_update_with_air_locomotor();
    ai.cur_locomotor_set = LocomotorSetType::Supersonic;
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = SURFACE_GROUND;

    assert!(!ai.is_doing_ground_movement());
}

#[test]
fn is_path_available_checks_requested_destination_not_any_path() {
    let _lock = crate::test_sync::lock();
    let _map = InitializedPathfinder::new();
    let owner_id = 7402;
    let (_owner, _owner_cleanup) =
        register_collision_object(owner_id, Coord3D::new(1.0, 2.0, 0.0), 0.0, None);
    let mut ai = ai_update();
    ai.path = Some(vec![
        Coord3D::new(1.0, 2.0, 0.0),
        Coord3D::new(10.0, 10.0, 0.0),
    ]);

    assert!(ai.is_path_available(Coord3D::new(10.1, 10.1, 0.0)));
    assert!(!ai.is_path_available(Coord3D::new(99.0, 99.0, 0.0)));

    ai.set_final_position(Coord3D::new(1.0, 2.0, 0.0));
    assert!(!ai.is_path_available(Coord3D::new(99.0, 99.0, 0.0)));

    let mut ai = ground_path_ai(owner_id);
    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));
    ai.set_final_position(Coord3D::new(1.0, 2.0, 0.0));
    assert!(ai.is_path_available(Coord3D::new(99.0, 99.0, 0.0)));
    assert!(!ai.is_path_available(Coord3D::new(20_000.0, 20_000.0, 0.0)));
}

#[test]
fn blocked_by_detects_live_ground_object_ahead_like_cpp() {
    let owner_id = 7_301;
    let other_id = 7_302;
    let (_owner, _owner_cleanup) = register_collision_object(owner_id, Coord3D::ZERO, 0.0, None);
    let (_other, _other_cleanup) = register_collision_object(
        other_id,
        Coord3D::new(20.0, 0.0, 0.0),
        0.0,
        Some(CollisionAi {
            ground: true,
            ..CollisionAi::default()
        }),
    );
    let mut ai = AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(AIUpdateModuleData::default()),
        owner_id,
    );
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = SURFACE_GROUND;
    ai.is_moving = true;
    ai.path = Some(vec![Coord3D::new(100.0, 0.0, 0.0)]);

    assert!(ai.blocked_by(other_id));
}

#[test]
fn blocked_by_ignores_near_final_goal_like_cpp() {
    let owner_id = 7_303;
    let other_id = 7_304;
    let (_owner, _owner_cleanup) = register_collision_object(owner_id, Coord3D::ZERO, 0.0, None);
    let (_other, _other_cleanup) = register_collision_object(
        other_id,
        Coord3D::new(2.0, 0.0, 0.0),
        0.0,
        Some(CollisionAi {
            ground: true,
            ..CollisionAi::default()
        }),
    );
    let mut ai = AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(AIUpdateModuleData::default()),
        owner_id,
    );
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = SURFACE_GROUND;
    ai.is_moving = true;
    ai.path = Some(vec![Coord3D::new(5.0, 5.0, 0.0)]);

    assert!(!ai.blocked_by(other_id));
}

#[test]
fn calculate_max_blocked_speed_returns_zero_when_other_moves_toward_owner_like_cpp() {
    let owner_id = 7_305;
    let other_id = 7_306;
    let (_owner, _owner_cleanup) = register_collision_object(owner_id, Coord3D::ZERO, 0.0, None);
    let (_other, _other_cleanup) = register_collision_object(
        other_id,
        Coord3D::new(20.0, 0.0, 0.0),
        std::f32::consts::PI,
        Some(CollisionAi {
            ground: true,
            ..CollisionAi::default()
        }),
    );
    let mut ai = AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(AIUpdateModuleData::default()),
        owner_id,
    );
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = SURFACE_GROUND;
    ai.cur_max_blocked_speed = 12.0;

    assert_eq!(ai.calculate_max_blocked_speed(other_id), 0.0);
}

#[test]
fn process_collision_marks_stationary_blocker_stuck_like_cpp() {
    let owner_id = 7_307;
    let other_id = 7_308;
    let (_owner, _owner_cleanup) = register_collision_object(owner_id, Coord3D::ZERO, 0.0, None);
    let (_other, _other_cleanup) = register_collision_object(
        other_id,
        Coord3D::new(20.0, 0.0, 0.0),
        std::f32::consts::PI,
        Some(CollisionAi {
            ground: true,
            ..CollisionAi::default()
        }),
    );
    let mut ai = AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(AIUpdateModuleData::default()),
        owner_id,
    );
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = SURFACE_GROUND;
    ai.cur_max_blocked_speed = AI_FAST_AS_POSSIBLE;
    ai.is_moving = true;
    ai.path = Some(vec![Coord3D::new(100.0, 0.0, 0.0)]);

    assert!(!ai.process_collision(other_id));
    assert!(ai.is_blocked());
    assert_eq!(ai.get_blocked_frames(), 1);
    assert_eq!(ai.cur_max_blocked_speed, 0.0);
    assert!(ai.is_blocked_and_stuck());
}

#[test]
fn process_collision_panicking_infantry_applies_force_before_blocked_latch() {
    let owner_id = 7_420;
    let other_id = 7_421;
    let (owner, _owner_cleanup) = register_collision_object(
        owner_id,
        Coord3D::ZERO,
        0.0,
        Some(CollisionAi {
            ground: true,
            state: Some(AIStateType::Panic as u32),
            ..CollisionAi::default()
        }),
    );
    let mut owner_template =
        crate::common::DefaultThingTemplate::new("PanickingInfantry".to_string());
    owner_template.add_kind_of(KindOf::Infantry);
    owner
        .write()
        .unwrap()
        .set_template_for_test(Arc::new(owner_template));

    let (other, _other_cleanup) = register_collision_object(
        other_id,
        Coord3D::new(20.0, 0.0, 0.0),
        std::f32::consts::PI,
        Some(CollisionAi {
            ground: true,
            ..CollisionAi::default()
        }),
    );
    let mut other_template =
        crate::common::DefaultThingTemplate::new("BlockingVehicle".to_string());
    other_template.add_kind_of(KindOf::Vehicle);
    other
        .write()
        .unwrap()
        .set_template_for_test(Arc::new(other_template));

    let mut ai = AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(AIUpdateModuleData::default()),
        owner_id,
    );
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = SURFACE_GROUND;
    ai.cur_max_blocked_speed = AI_FAST_AS_POSSIBLE;
    ai.is_moving = true;
    ai.path = Some(vec![Coord3D::new(100.0, 0.0, 0.0)]);

    assert!(ai.process_collision(other_id));
    assert!(!ai.is_blocked());
    assert_eq!(ai.get_blocked_frames(), 0);
}

#[test]
fn need_to_rotate_uses_owner_facing_and_path_direction_like_cpp() {
    let owner_id = 7_309;
    let (_owner, _owner_cleanup) = register_collision_object(owner_id, Coord3D::ZERO, 0.0, None);
    let mut ai = AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(AIUpdateModuleData::default()),
        owner_id,
    );

    ai.path = Some(vec![Coord3D::new(10.0, 0.0, 0.0)]);
    assert!(!ai.need_to_rotate());

    ai.path = Some(vec![Coord3D::new(0.0, 10.0, 0.0)]);
    assert!(ai.need_to_rotate());

    ai.waiting_for_path = true;
    ai.path = None;
    assert!(ai.need_to_rotate());
}

#[test]
fn do_pathfind_approach_builds_current_bridge_path() {
    let _lock = crate::test_sync::lock();
    let _map = InitializedPathfinder::new();
    let owner_id = 7403;
    let (_owner, _owner_cleanup) =
        register_collision_object(owner_id, Coord3D::new(3.0, 4.0, 0.0), 0.0, None);
    let mut ai = ground_path_ai(owner_id);
    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));
    ai.set_final_position(Coord3D::new(3.0, 4.0, 0.0));

    ai.request_approach_path(Coord3D::new(12.0, 16.0, 0.0));
    ai.do_pathfind();

    assert!(!ai.is_waiting_for_path());
    assert!(ai.is_approach_path);
    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::PositionOnPath);
    let path = ai.get_path().as_ref().unwrap();
    assert_eq!(path.first().copied(), Some(Coord3D::new(3.0, 4.0, 0.0)));
    // C++ findClosestPath/buildActualPath ends at the ten-unit goal
    // cell center; radius-zero geometry selects centerInCell.
    assert_eq!(path.last().copied(), Some(Coord3D::new(15.0, 15.0, 0.0)));
}

#[test]
fn do_pathfind_attack_fallback_clears_attack_flag_like_cpp() {
    let _lock = crate::test_sync::lock();
    let _map = InitializedPathfinder::new();
    let owner_id = 7404;
    let (_owner, _owner_cleanup) =
        register_collision_object(owner_id, Coord3D::new(6.0, 7.0, 0.0), 0.0, None);
    let mut ai = ground_path_ai(owner_id);
    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));
    ai.set_final_position(Coord3D::new(6.0, 7.0, 0.0));

    ai.request_attack_path(123, Coord3D::new(18.0, 21.0, 0.0));
    ai.do_pathfind();

    assert!(!ai.is_waiting_for_path());
    assert!(!ai.is_attack_path);
    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::PositionOnPath);
    let path = ai.get_path().as_ref().unwrap();
    assert_eq!(path.first().copied(), Some(Coord3D::new(6.0, 7.0, 0.0)));
    assert_eq!(path.last().copied(), Some(Coord3D::new(18.0, 21.0, 0.0)));
}

fn legacy_ai_fixture_child(name: &str) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        matches!(
            crate::test_process::run_bounded(
                name.strip_prefix("gamelogic::").unwrap_or(name),
                "GENERALS_LEGACY_AI_FRAME_CHILD",
            ),
            crate::test_process::TestProcess::Child
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = name;
        true
    }
}

#[test]
fn do_pathfind_attack_in_range_finishes_without_move_path_like_cpp() {
    if !legacy_ai_fixture_child(concat!(
        module_path!(),
        "::do_pathfind_attack_in_range_finishes_without_move_path_like_cpp"
    )) {
        return;
    }
    let owner_id = 7_401;
    let victim_id = 7_402;
    let (owner, _owner_cleanup) = register_collision_object(owner_id, Coord3D::ZERO, 0.0, None);
    add_primary_weapon(&mut owner.write().unwrap(), 80.0);
    let (_victim, _victim_cleanup) =
        register_collision_object(victim_id, Coord3D::new(20.0, 0.0, 0.0), 0.0, None);
    let mut ai = AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(AIUpdateModuleData::default()),
        owner_id,
    );
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = SURFACE_GROUND;
    ai.path = Some(vec![Coord3D::ZERO, Coord3D::new(4.0, 0.0, 0.0)]);
    ai.path_timestamp = 1;

    let mut logic = crate::system::game_logic::lock_game_logic().unwrap();
    logic.set_current_frame(10);
    drop(logic);

    ai.request_attack_path(victim_id, Coord3D::new(20.0, 0.0, 0.0));
    ai.do_pathfind();

    assert!(!ai.is_waiting_for_path());
    assert!(ai.is_attack_path);
    assert!(ai.get_path().is_none());
    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::None);

    let mut logic = crate::system::game_logic::lock_game_logic().unwrap();
    logic.set_current_frame(0);
}

#[test]
fn do_pathfind_attack_reuses_recent_stuck_path_like_cpp() {
    if !legacy_ai_fixture_child(concat!(
        module_path!(),
        "::do_pathfind_attack_reuses_recent_stuck_path_like_cpp"
    )) {
        return;
    }
    let owner_id = 7_403;
    let victim_id = 7_404;
    let (owner, _owner_cleanup) = register_collision_object(owner_id, Coord3D::ZERO, 0.0, None);
    add_primary_weapon(&mut owner.write().unwrap(), 5.0);
    let (_victim, _victim_cleanup) =
        register_collision_object(victim_id, Coord3D::new(90.0, 0.0, 0.0), 0.0, None);
    let mut logic = crate::system::game_logic::lock_game_logic().unwrap();
    logic.set_current_frame(400);
    drop(logic);

    let mut ai = AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(AIUpdateModuleData::default()),
        owner_id,
    );
    ai.cur_locomotor_tag = 1;
    ai.cur_locomotor_surfaces = SURFACE_GROUND;
    ai.path = Some(vec![Coord3D::ZERO, Coord3D::new(12.0, 0.0, 0.0)]);
    ai.path_timestamp = 399;
    ai.is_blocked = true;
    ai.is_blocked_and_stuck = true;
    ai.blocked_frames = 8;

    ai.request_attack_path(victim_id, Coord3D::new(90.0, 0.0, 0.0));
    ai.do_pathfind();

    assert!(ai.is_attack_path);
    assert!(ai.get_path().is_some());
    assert_eq!(ai.get_blocked_frames(), 0);
    assert!(!ai.is_blocked());
    assert!(!ai.is_blocked_and_stuck());
    assert_eq!(ai.ignore_collisions_until, 400 + LOGICFRAMES_PER_SECOND * 2);

    let mut logic = crate::system::game_logic::lock_game_logic().unwrap();
    logic.set_current_frame(0);
}

#[test]
fn do_pathfind_safe_path_builds_escape_path_like_cpp_contract() {
    let _lock = crate::test_sync::lock();
    let _map = InitializedPathfinder::new();
    let owner_id = 7405;
    let (_owner, _owner_cleanup) =
        register_collision_object(owner_id, Coord3D::new(10.0, 10.0, 0.0), 0.0, None);
    let mut ai = ground_path_ai(owner_id);
    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));
    ai.set_final_position(Coord3D::new(10.0, 10.0, 0.0));

    ai.request_safe_path(777);
    ai.do_pathfind();

    assert!(!ai.is_waiting_for_path());
    assert!(ai.is_safe_path);
    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::PositionOnPath);
    let path = ai.get_path().as_ref().expect("safe path should be set");
    assert_eq!(path[0], Coord3D::new(10.0, 10.0, 0.0));
    assert_ne!(path[1], Coord3D::new(10.0, 10.0, 0.0));
    assert_eq!(path[1].z, 0.0);
}

#[test]
fn do_locomotor_without_current_locomotor_preserves_blocked_speed_like_cpp() {
    let mut ai = ai_update();
    ai.cur_max_blocked_speed = 12.0;
    ai.is_blocked = true;

    assert_eq!(ai.do_locomotor(), 0);
    assert_eq!(ai.blocked_frames, 1);
    assert!(!ai.is_blocked);
    assert_eq!(ai.cur_max_blocked_speed, 12.0);
}

#[test]
fn do_locomotor_with_current_locomotor_resets_blocked_speed_like_cpp() {
    let mut ai = ai_update_with_locomotors();
    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));
    ai.cur_max_blocked_speed = 12.0;
    ai.is_blocked = true;

    assert_eq!(ai.do_locomotor(), 0);
    assert_eq!(ai.blocked_frames, 1);
    assert!(!ai.is_blocked);
    assert_eq!(ai.cur_max_blocked_speed, AI_FAST_AS_POSSIBLE);

    assert_eq!(ai.do_locomotor(), 0);
    assert_eq!(ai.blocked_frames, 0);
}

#[test]
fn ignore_collision_time_uses_absolute_expiry_frame_like_cpp() {
    if !legacy_ai_fixture_child(concat!(
        module_path!(),
        "::ignore_collision_time_uses_absolute_expiry_frame_like_cpp"
    )) {
        return;
    }
    let mut logic = crate::system::game_logic::lock_game_logic().unwrap();
    logic.set_current_frame(100);
    drop(logic);

    let mut ai = ai_update();
    ai.set_ignore_collision_time(LOGICFRAMES_PER_SECOND * 2);

    assert_eq!(ai.ignore_collisions_until, 100 + LOGICFRAMES_PER_SECOND * 2);

    let mut logic = crate::system::game_logic::lock_game_logic().unwrap();
    logic.set_current_frame(u64::from(ai.ignore_collisions_until));
    drop(logic);

    assert!(!ai.process_collision(42));
    assert!(!ai.can_path_through_units);

    let mut logic = crate::system::game_logic::lock_game_logic().unwrap();
    logic.set_current_frame(0);
}

#[test]
fn do_locomotor_waits_forever_for_pending_path_with_current_locomotor_like_cpp() {
    let mut ai = ai_update_with_locomotors();
    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));
    ai.locomotor_goal_type = LocoGoalType::PositionOnPath;
    ai.waiting_for_path = true;
    ai.path = None;

    assert_eq!(ai.do_locomotor(), u32::MAX);
    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::PositionOnPath);
}

#[test]
fn do_locomotor_without_current_locomotor_does_not_wait_for_pending_path_like_cpp() {
    let mut ai = ai_update();
    ai.locomotor_goal_type = LocoGoalType::PositionOnPath;
    ai.waiting_for_path = true;
    ai.path = None;

    assert_eq!(ai.do_locomotor(), 0);
    assert_eq!(ai.get_locomotor_goal_type(), LocoGoalType::PositionOnPath);
}

#[test]
fn do_locomotor_explicit_goal_moves_owner_with_locomotor_like_cpp() {
    crate::modules::owned_native_explicit_goal_control();
}

#[test]
fn do_locomotor_path_goal_moves_toward_next_path_point_like_cpp() {
    let owner_id = 7_502;
    let (owner, _owner_cleanup) = register_collision_object(owner_id, Coord3D::ZERO, 0.0, None);
    let mut data = AIUpdateModuleData::default();
    data.add_locomotor_set_entry(LocomotorSetType::Normal, "Wheeled".into());
    let mut ai = with_stub_locomotors(AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(data),
        owner_id,
    ));
    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));
    ai.path = Some(vec![
        Coord3D::ZERO,
        Coord3D::new(30.0, 0.0, 0.0),
        Coord3D::new(60.0, 0.0, 0.0),
    ]);
    ai.set_locomotor_goal_position_on_path();

    assert_eq!(ai.do_locomotor(), 0);

    let position = *owner.read().unwrap().get_position();
    assert!(position.x > 0.0);
    assert!(position.x < 30.0);
    assert!(ai.cur_locomotor_speed > 0.0);
}

#[test]
fn do_locomotor_angle_goal_rotates_owner_with_locomotor_like_cpp() {
    let owner_id = 7_503;
    let (owner, _owner_cleanup) = register_collision_object(owner_id, Coord3D::ZERO, 0.0, None);
    let mut data = AIUpdateModuleData::default();
    data.add_locomotor_set_entry(LocomotorSetType::Normal, "Wheeled".into());
    let mut ai = with_stub_locomotors(AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(data),
        owner_id,
    ));
    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));

    ai.set_locomotor_goal_orientation(std::f32::consts::FRAC_PI_2);
    assert_eq!(ai.do_locomotor(), 0);

    let orientation = owner.read().unwrap().get_orientation();
    assert!(orientation > 0.0);
    assert!(orientation < std::f32::consts::FRAC_PI_2);
    assert!(!ai.do_final_position);
}

#[test]
fn choose_locomotor_set_fails_without_ini_set_like_cpp() {
    let mut ai = ai_update_with_locomotors();

    assert!(!ai.choose_locomotor_set(LocomotorSetType::Wander));
    assert_eq!(ai.get_cur_locomotor_set(), LocomotorSetType::Invalid);
    assert_eq!(ai.cur_locomotor_tag, 0);
}

#[test]
fn choose_locomotor_set_selects_available_template_like_cpp() {
    let mut ai = ai_update_with_locomotors();

    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));
    assert_eq!(ai.get_cur_locomotor_set(), LocomotorSetType::Normal);
    assert_eq!(ai.locomotor_set_tag, 1);
    assert_ne!(ai.cur_locomotor_tag, 0);
    assert_eq!(ai.cur_locomotor_template.as_str(), "Wheeled");
    assert_eq!(ai.cur_locomotor_surfaces, SURFACE_GROUND);
    assert_eq!(ai.get_cur_locomotor_speed(), 15.0);
}

#[test]
fn choose_locomotor_preserves_previous_when_no_current_cell_locomotor_like_cpp() {
    let mut ai = ai_update();
    ai.cur_locomotor_set = LocomotorSetType::Wander;
    ai.cur_locomotor_tag = 77;
    ai.cur_locomotor_template = "Wheeled".into();
    ai.cur_locomotor_surfaces = SURFACE_GROUND;

    ai.choose_locomotor_from_current_set();

    assert_eq!(ai.cur_locomotor_tag, 77);
    assert_eq!(ai.cur_locomotor_template.as_str(), "Wheeled");
    assert_eq!(ai.cur_locomotor_surfaces, SURFACE_GROUND);
    assert_eq!(ai.get_cur_locomotor_speed(), 15.0);
}

#[test]
fn choose_locomotor_falls_back_to_ground_when_no_current_cell_locomotor_like_cpp() {
    let mut data = AIUpdateModuleData::default();
    data.add_locomotor_set_entry(LocomotorSetType::Normal, "Thrust".into());
    data.add_locomotor_set_entry(LocomotorSetType::Normal, "Wheeled".into());
    let mut ai = with_stub_locomotors(AIUpdateInterface::new(ModuleDataHandle::new(data)));
    ai.cur_locomotor_set = LocomotorSetType::Normal;

    ai.choose_locomotor_from_current_set();

    assert_eq!(ai.cur_locomotor_tag, 2);
    assert_eq!(ai.cur_locomotor_template.as_str(), "Wheeled");
    assert_eq!(ai.cur_locomotor_surfaces, SURFACE_GROUND);
}

#[test]
fn choose_locomotor_uses_pathfinder_valid_cell_like_cpp() {
    let _lock = crate::test_sync::lock();
    let _map = InitializedPathfinder::new();
    let object_id = 7_201;
    let position = Coord3D::new(48.0, 48.0, 0.0);
    let object = Arc::new(RwLock::new(Object::new_test(object_id, 100.0)));
    object.write().unwrap().set_position(&position).unwrap();
    OBJECT_REGISTRY.register_object(object_id, &object);
    let _object_cleanup = RegisteredObjectCleanup(object_id);

    let ai_store = crate::ai::the_ai();
    let pathfinder = ai_store.read().ok().and_then(|ai| ai.pathfinder()).unwrap();
    pathfinder
        .write()
        .unwrap()
        .set_cell_type_for_test(&position, PathfindCellType::Water);
    let _cell_cleanup = PathfinderCellCleanup(position);

    let mut data = AIUpdateModuleData::default();
    data.add_locomotor_set_entry(LocomotorSetType::Normal, "Wheeled".into());
    data.add_locomotor_set_entry(LocomotorSetType::Normal, "Hover".into());
    let mut ai = with_stub_locomotors(AIUpdateInterface::new_for_object(
        ModuleDataHandle::new(data),
        object_id,
    ));
    ai.cur_locomotor_set = LocomotorSetType::Normal;

    ai.choose_locomotor_from_current_set();

    assert_eq!(ai.cur_locomotor_tag, 2);
    assert_eq!(ai.cur_locomotor_template.as_str(), "Hover");
    assert_eq!(ai.cur_locomotor_surfaces, SURFACE_GROUND | SURFACE_WATER);
}

#[test]
fn do_locomotor_reselects_current_locomotor_like_cpp() {
    let mut ai = ai_update_with_locomotors();
    assert!(ai.choose_locomotor_set_explicit(LocomotorSetType::Normal));
    assert_eq!(ai.cur_locomotor_tag, 0);

    ai.do_locomotor();

    assert_ne!(ai.cur_locomotor_tag, 0);
    assert_eq!(ai.cur_locomotor_template.as_str(), "Wheeled");
    assert_eq!(ai.cur_locomotor_surfaces, SURFACE_GROUND);
}

#[test]
fn set_locomotor_upgrade_reselects_normal_set_like_cpp() {
    let mut ai = ai_update_with_locomotors();

    assert!(ai.choose_locomotor_set(LocomotorSetType::Normal));
    ai.set_locomotor_upgrade(true);

    assert_eq!(ai.get_cur_locomotor_set(), LocomotorSetType::NormalUpgraded);
    assert_ne!(ai.cur_locomotor_tag, 0);
}
