//! Real match-local factory inputs. No process registry, published world, or RNG restore.
use super::*;
use crate::object::body::active_body::BodyDefinitionCatalog;
use crate::object::collide::collision_system::CollisionSystem;
use crate::object::{
    Object,
    object_factory::{ObjectCreationFlags, ObjectFactory},
};
use crate::system::game_logic::GameLogic;
use game_engine::common::random_value::RandomState;
use game_engine::common::thing::{module_factory::ModuleFactory, thing_factory::ThingFactory};
use std::collections::HashMap;

pub(super) struct MinefieldFixture {
    pub id: u32,
    pub template: String,
    pub factory: ObjectFactory,
    scheduler: GameLogic,
    definitions: ThingFactory,
    modules: ModuleFactory,
    bodies: Arc<BodyDefinitionCatalog>,
    terrain: crate::terrain::TerrainLogic,
    collision: CollisionSystem,
    random: RandomState,
}
impl MinefieldFixture {
    pub fn new(id: u32) -> Self {
        let template = format!("OwnedMinefieldFixtureMine{id}");
        let mut definitions = ThingFactory::new();
        assert_eq!(definitions.load_ini_text(&format!("Object {template}\n KindOf = MINE\n Geometry = CYLINDER\n GeometryMajorRadius = 3.0\n GeometryMinorRadius = 3.0\n GeometryHeight = 1.0\nEnd\nObject OwnedMinefieldSource\n Geometry = CYLINDER\n GeometryMajorRadius = 20.0\n GeometryMinorRadius = 20.0\n GeometryHeight = 1.0\nEnd\nObject OwnedMinefieldStructure\n KindOf = STRUCTURE\n Geometry = CYLINDER\n GeometryMajorRadius = 4.0\n GeometryMinorRadius = 4.0\n GeometryHeight = 4.0\nEnd\nObject OwnedMinefieldBoxStructure\n KindOf = STRUCTURE\n Geometry = BOX\n GeometryMajorRadius = 20.0\n GeometryMinorRadius = 2.0\n GeometryHeight = 4.0\nEnd\n")), 4);
        let mut map = crate::system::map_loader::MapData::new();
        map.width = 64;
        map.height = 64;
        map.heightmap = vec![24; 64 * 64];
        map.boundaries = vec![crate::common::ICoord2D::new(64, 64)];
        let mut terrain = crate::terrain::TerrainLogic::new();
        terrain.load_map_geometry(map);
        let mut fixture = Self {
            id,
            template,
            factory: ObjectFactory::new(),
            scheduler: GameLogic::new(),
            definitions,
            modules: ModuleFactory::new(),
            bodies: Arc::new(
                BodyDefinitionCatalog::new(
                    Some(&game_engine::common::global_data::GlobalData::default()),
                    HashMap::new(),
                    HashMap::new(),
                )
                .expect("body definition catalog"),
            ),
            terrain,
            collision: CollisionSystem::new(),
            random: RandomState::default(),
        };
        let template = fixture.definition("OwnedMinefieldSource");
        let mut lookup = |_name: &str| Ok(None);
        fixture
            .factory
            .prepare_saved_object(
                template,
                id,
                &mut lookup,
                fixture.bodies.clone(),
                &fixture.modules,
                Some(false),
            )
            .expect("prepare minefield source object");
        let owner = fixture
            .factory
            .get_object(id)
            .expect("minefield source object in factory")
            .get_base_object()
            .expect("minefield source base object");
        fixture
            .scheduler
            .track_object_in_update_list(owner)
            .expect("track minefield source in update list");
        fixture.position(id, Coord3D::new(128.0, 128.0, 3.0), 0.0);
        fixture
    }
    fn definition(&self, name: &str) -> Arc<dyn crate::common::ThingTemplate> {
        crate::helpers::adapt_owned_thing_template(
            self.definitions
                .find_template(name, false)
                .expect("authored definition"),
        )
    }
    fn position(&mut self, id: u32, position: Coord3D, orientation: f32) {
        let owner = self
            .factory
            .get_object(id)
            .expect("positioned object in factory")
            .get_base_object()
            .expect("positioned base object");
        let mut owner = owner.write().expect("lock positioned object for write");
        let bounds = owner.get_geometry_info().bounds();
        let radius = (bounds.max.x - bounds.min.x).max(bounds.max.y - bounds.min.y) * 0.5;
        self.collision
            .register_object(
                id,
                crate::object::collide::Coord3D::new(position.x, position.y, position.z),
                crate::object::collide::collision_geometry::GeometryInfo::new_cylinder(
                    radius, 1.0, false,
                ),
                None,
            )
            .expect("register object in collision system");
        let matrix = glam::Mat4::from_rotation_translation(
            glam::Quat::from_rotation_z(orientation),
            glam::Vec3::new(position.x, position.y, position.z),
        );
        owner
            .set_transform_matrix_with_services(
                &matrix,
                &self.terrain,
                &mut self.collision,
                0,
                &mut |_| {},
                &mut |_| {},
            )
            .expect("set object transform matrix");
    }
    fn spawn(&mut self, name: &str, position: Coord3D, orientation: f32) -> u32 {
        let template = self.definition(name);
        let mut lookup = |_name: &str| Ok(None);
        let id = self
            .factory
            .prepare_object_owned(
                &mut self.scheduler,
                template,
                Coord3D::ZERO,
                None,
                ObjectCreationFlags::NO_AI,
                &mut lookup,
                self.bodies.clone(),
                &self.modules,
                Some(false),
            )
            .expect("prepare spawned fixture object");
        self.position(id, position, orientation);
        id
    }
    pub fn behavior(&self, on_death: bool) -> GenerateMinefieldBehavior {
        GenerateMinefieldBehavior::new_from_config(
            self.id,
            GenerateMinefieldBehaviorModuleData {
                module_tag_name_key: 0,
                upgrade_mux_data: crate::upgrade::UpgradeMuxData::default(),
                mine_name: self.template.clone(),
                mine_name_upgraded: None,
                mine_upgrade_trigger: None,
                generation_fx: None,
                distance_around_object: 8.0,
                mines_per_square_foot: 0.01,
                random_jitter: 0.0,
                skip_if_this_much_under_structure: 0.33,
                on_death,
                border_only: true,
                always_circular: true,
                upgradable: true,
                smart_border: false,
                smart_border_skip_interior: true,
            },
        )
    }
    pub fn spawn_structure(&mut self, position: Coord3D) -> u32 {
        self.spawn("OwnedMinefieldStructure", position, 0.0)
    }
    pub fn spawn_box_structure(&mut self, position: Coord3D, orientation: f32) -> u32 {
        self.spawn("OwnedMinefieldBoxStructure", position, orientation)
    }
    pub fn assert_real_mines(&self, behavior: &GenerateMinefieldBehavior) -> Vec<u32> {
        let ids = behavior.get_mine_list();
        assert!(
            !ids.is_empty(),
            "generation must create actual factory mines"
        );
        let (geometry, radius) = self
            .preflight(self.id, &self.template)
            .expect("preflight minefield placement");
        let field_radius = geometry.major_radius + 8.0;
        let expected = (2.0 * std::f32::consts::PI * field_radius / (2.0 * radius)).ceil() as usize;
        assert_eq!(ids.len(), expected);
        for id in &ids {
            let owner = self
                .factory
                .get_object(*id)
                .expect("mine object in factory")
                .get_base_object()
                .expect("mine base object");
            assert!(Arc::ptr_eq(
                &owner,
                &self
                    .scheduler
                    .find_object_by_id(*id)
                    .expect("mine object in scheduler")
            ));
            let mine = owner.read().expect("lock mine object for read");
            assert_eq!(mine.get_producer_id(), self.id);
            assert_eq!(mine.get_template().get_name().as_str(), self.template);
            assert!(mine.is_kind_of(crate::common::KindOf::Mine));
            let dx = mine.get_position().x - geometry.center.x;
            let dy = mine.get_position().y - geometry.center.y;
            assert!(((dx * dx + dy * dy).sqrt() - field_radius).abs() < 0.001);
        }
        ids
    }
}
impl MinefieldPlacement for MinefieldFixture {
    fn preflight(&self, owner: u32, template: &str) -> BehaviorResult<(GeometryInfo, f32)> {
        let actor = self
            .scheduler
            .find_object_by_id(owner)
            .ok_or(BehaviorError::ObjectNotFound { id: owner })?;
        let actor = actor
            .read()
            .map_err(|_| BehaviorError::ServiceUnavailable("owner poisoned".into()))?;
        let geom = actor.get_geometry_info();
        let bounds = geom.bounds();
        let definition = self.definition(template);
        if !definition.get_behavior_module_info().is_empty()
            || !definition.get_draw_module_info().is_empty()
        {
            return Err(BehaviorError::ServiceUnavailable(
                "mine module callbacks require supplied scoot/arming services".into(),
            ));
        }
        let is_circular =
            geom.get_geometry_type() != game_engine::common::system::GeometryType::Box;
        Ok((
            GeometryInfo {
                center: *actor.get_position(),
                major_radius: (bounds.max.x - bounds.min.x) * 0.5,
                minor_radius: (bounds.max.y - bounds.min.y) * 0.5,
                rotation: actor.get_orientation(),
                is_circular,
            },
            definition
                .get_template_geometry_info()
                .get_bounding_circle_radius(),
        ))
    }
    fn random_real(&mut self, low: f32, high: f32) -> f32 {
        self.random.next_real(low, high)
    }
    fn ground_height(&self, x: f32, y: f32) -> Option<f32> {
        Some(self.terrain.get_ground_height(x, y, None))
    }
    fn place(
        &mut self,
        owner: u32,
        template: &str,
        position: &Coord3D,
        skip: f32,
    ) -> BehaviorResult<u32> {
        self.preflight(owner, template)?;
        let mut highest = *position;
        highest.z = 99999.0;
        if self.terrain.get_highest_layer_for_destination(&highest)
            == crate::path::PathfindLayerEnum::Ground
            && (self
                .terrain
                .is_underwater(position.x, position.y, None, None)
                || self.terrain.is_cliff_cell(position.x, position.y))
        {
            return Err(BehaviorError::InvalidPosition);
        }
        // C++ consumes orientation after terrain validity and before overlap rejection.
        let orientation = self
            .random
            .next_real(-std::f32::consts::PI, std::f32::consts::PI);
        // C++ GenerateMinefieldBehavior.cpp:187-197 via iteratePotentialCollisions.
        let query = mine_structure_query_geometry(
            &self.definition(template).get_template_geometry_info(),
            skip,
        );
        let max_dist = query.get_bounding_sphere_radius() * 1.1;
        for id in self.scheduler.get_all_object_ids().to_vec() {
            let actor = self
                .scheduler
                .find_object_by_id(id)
                .expect("scheduled object during overlap check");
            let them = actor
                .read()
                .expect("lock scheduled object for overlap check");
            let geometry = them.get_geometry_info();
            let other = them.get_position();
            let center_z = (geometry.bounds().min.z + geometry.bounds().max.z) * 0.5;
            let (dx, dy, dz) = (other.x - position.x, other.y - position.y, other.z + center_z - position.z);
            let boundary = ((dx * dx + dy * dy + dz * dz).sqrt() - geometry.get_bounding_sphere_radius()).max(0.0);
            if boundary <= max_dist
                && mine_would_collide(position, &query, orientation, other, &geometry, them.get_orientation())
                && them.is_kind_of(crate::common::KindOf::Structure)
            {
                return Err(BehaviorError::NoSpaceAvailable);
            }
        }
        let id = self.spawn(template, *position, orientation);
        let source = self
            .scheduler
            .find_object_by_id(owner)
            .expect("minefield owner in scheduler");
        let mine = self
            .scheduler
            .find_object_by_id(id)
            .expect("spawned mine in scheduler");
        mine.write()
            .expect("lock spawned mine for write")
            .set_producer(Some(&*source.read().expect("lock minefield owner for read")));
        Ok(id)
    }
    fn remove(&mut self, owner: u32, mine: u32) -> BehaviorResult<()> {
        let actor = self
            .scheduler
            .find_object_by_id(mine)
            .ok_or(BehaviorError::ObjectNotFound { id: mine })?;
        let plan = {
            let mut object = actor.write().expect("lock mine for destroy");
            if object.get_producer_id() != owner {
                return Err(BehaviorError::ServiceUnavailable(
                    "mine producer mismatch".into(),
                ));
            }
            let plan = object
                .native_destroy_plan()
                .map_err(BehaviorError::ServiceUnavailable)?;
            object.begin_native_destroy();
            plan
        };
        self.scheduler
            .queue_native_destroy(mine, &actor)
            .map_err(BehaviorError::ServiceUnavailable)?;
        actor
            .write()
            .expect("lock mine to mark destroy notified")
            .mark_native_destroy_notified();
        plan.notify_delete()
            .map_err(BehaviorError::ServiceUnavailable)?;
        self.factory.track_destroyed_object(mine);
        Ok(())
    }
}

#[test]
fn actual_structure_rejection_and_factory_creation_are_match_local() {
    let mut fixture = MinefieldFixture::new(98_104);
    let blocked = Coord3D::new(192.0, 192.0, 3.0);
    let free = Coord3D::new(224.0, 192.0, 3.0);
    let obstruction = fixture.spawn_structure(blocked);
    assert!(
        fixture
            .scheduler
            .find_object_by_id(obstruction)
            .expect("obstruction structure in scheduler")
            .read()
            .expect("lock obstruction structure for read")
            .is_kind_of(crate::common::KindOf::Structure)
    );
    let before = fixture.scheduler.get_all_object_ids().to_vec();
    let template = fixture.template.clone();
    assert!(matches!(
        fixture.place(fixture.id, &template, &blocked, 0.33),
        Err(BehaviorError::NoSpaceAvailable)
    ));
    assert_eq!(fixture.scheduler.get_all_object_ids(), before);
    let id = fixture
        .place(fixture.id, &template, &free, 0.33)
        .expect("place mine in free position");
    let mine = fixture
        .scheduler
        .find_object_by_id(id)
        .expect("placed mine in scheduler");
    let mine = mine.read().expect("lock placed mine for read");
    assert_eq!(mine.get_producer_id(), fixture.id);
    assert_eq!(*mine.get_position(), free);
    assert!(mine.is_kind_of(crate::common::KindOf::Mine));
    assert_eq!(mine.get_template().get_name().as_str(), template);
    assert_eq!(
        fixture.scheduler.get_all_object_ids().len(),
        before.len() + 1
    );
}

#[test]
fn same_id_minefields_create_and_clear_only_the_supplied_match() {
    let mut first = MinefieldFixture::new(98_105);
    let mut second = MinefieldFixture::new(98_105);
    let mut first_behavior = first.behavior(false);
    let second_behavior = second.behavior(false);
    first_behavior
        .place_mines_owned(&mut first)
        .expect("place mines in first match");
    let ids = first.assert_real_mines(&first_behavior);
    assert!(!second_behavior.get_statistics().is_generated);
    assert_eq!(second.scheduler.get_all_object_ids(), &[second.id]);
    // A constructor and an operation on the peer cannot redirect first's owner.
    let mut peer = second.behavior(false);
    peer.place_mines_owned(&mut second)
        .expect("place mines in second match");
    let peer_ids = second.assert_real_mines(&peer);
    first_behavior
        .clear_mines_owned(&mut first)
        .expect("clear mines in first match");
    for id in ids {
        assert!(
            first
                .scheduler
                .find_object_by_id(id)
                .expect("first match mine in scheduler")
                .read()
                .expect("lock first match mine for read")
                .is_destroyed()
        );
    }
    for id in peer_ids {
        assert!(
            !second
                .scheduler
                .find_object_by_id(id)
                .expect("second match mine in scheduler")
                .read()
                .expect("lock second match mine for read")
                .is_destroyed()
        );
    }
    assert!(peer.get_statistics().is_generated);
}

#[derive(Debug, Default)]
struct OwnedGenFxRecorder {
    calls: std::sync::Mutex<usize>,
}
impl crate::common::FXListManagerInterface for OwnedGenFxRecorder {
    fn do_fx_pos(&self, fx: crate::common::FXListId, _: &crate::common::Coord3D, _: Option<&glam::Mat4>) {
        assert_eq!(fx, game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("AuthoredMineFX") as crate::common::FXListId);
        *self.calls.lock().expect("lock gen FX call counter") += 1;
    }
    fn do_fx_obj(&self, _: crate::common::FXListId, _: crate::common::ThingId) {}
    fn do_fx_for_object(&self, _: crate::common::FXListId, _: &Object) {}
    fn do_fx_for_host_objects(&self, _: crate::common::FXListId, _: &crate::helpers::HostFxObjectPose, _: Option<&crate::helpers::HostFxObjectPose>) {}
}

#[test]
fn owned_place_mines_plays_generation_fx_once_after_placement() {
    // GenerateMinefieldBehavior.cpp:431: genFX fires once after the mines exist.
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let stores = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        crate::system::engine_stores::with_active_stores(&stores, || {
            let recorder = Arc::new(OwnedGenFxRecorder::default());
            assert!(crate::helpers::register_fx_list_manager(recorder.clone()));
            let mut fixture = MinefieldFixture::new(98_106);
            let mut behavior = fixture.behavior(false);
            let mut data = behavior.config.handle().write();
            (&mut *data as &mut dyn std::any::Any)
                .downcast_mut::<GenerateMinefieldBehaviorModuleData>()
                .expect("GenerateMinefieldBehaviorModuleData downcast")
                .generation_fx = Some("AuthoredMineFX".into());
            drop(data);
            let before = fixture.scheduler.get_all_object_ids().len();
            behavior.place_mines_owned(&mut fixture).expect("owned place with genFX");
            assert!(fixture.scheduler.get_all_object_ids().len() > before, "mines placed");
            assert!(behavior.get_statistics().is_generated);
            assert_eq!(
                *recorder.calls.lock().expect("lock gen FX call counter"),
                1,
                "gen FX fires once"
            );
        })
    });
}

#[test]
fn missing_owner_errors_with_generated_flag_already_set() {
    // GenerateMinefieldBehavior.cpp:349-361 sets m_generated before resolving
    // the mine template/owner, so a failed placement never retries.
    let services = std::sync::Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&services, || {
    let mut fixture = MinefieldFixture::new(98_107);
    let mut behavior = fixture.behavior(false);
    behavior.object_id = 0xDEAD_BEEF;
    let before = fixture.scheduler.get_all_object_ids().to_vec();
    assert!(matches!(
        behavior.place_mines_owned(&mut fixture),
        Err(BehaviorError::ObjectNotFound { .. })
    ));
    assert!(behavior.get_statistics().is_generated);
    assert_eq!(fixture.scheduler.get_all_object_ids(), before);
    assert!(matches!(
        behavior.place_mines_owned(&mut fixture),
        Err(BehaviorError::MinefieldAlreadyGenerated)
    ));
    });
}

#[test]
fn emp_upgrade_destroys_old_mines_immediately_then_places_upgraded() {
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let stores = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        crate::system::engine_stores::with_active_stores(&stores, emp_upgrade_body)
    });
}

fn emp_upgrade_body() {
    let mut fixture = MinefieldFixture::new(98_133);
    let mut behavior = fixture.behavior(false);
    let mut data = behavior.config.handle().write();
    (&mut *data as &mut dyn std::any::Any)
        .downcast_mut::<GenerateMinefieldBehaviorModuleData>()
        .expect("GenerateMinefieldBehaviorModuleData downcast")
        .mine_name_upgraded = Some(fixture.template.clone());
    drop(data);
    behavior
        .place_mines_owned(&mut fixture)
        .expect("place initial mines before upgrade");
    let old = fixture.assert_real_mines(&behavior);
    assert_eq!(
        behavior
            .update_upgrade_owned(false, &mut fixture)
            .expect("update upgrade while untriggered"),
        UpdateSleepTime::None
    );
    assert_eq!(behavior.get_mine_list(), old);
    assert_eq!(
        behavior
            .update_upgrade_owned(true, &mut fixture)
            .expect("update upgrade when triggered"),
        UpdateSleepTime::None
    );
    // C++ GenerateMinefieldBehavior.cpp:456-464: destroyObject is synchronous,
    // so every old mine is already DESTROYED in the same update.
    for id in &old {
        assert!(
            fixture
                .scheduler
                .find_object_by_id(*id)
                .expect("old mine in scheduler")
                .read()
                .expect("lock old mine for read")
                .is_destroyed(),
            "old mine {id} must be destroyed in the upgrade update"
        );
    }
    let new = fixture.assert_real_mines(&behavior);
    assert!(new.iter().all(|id| !old.contains(id)));
    assert!(behavior.get_statistics().is_upgraded);
    assert_eq!(
        behavior
            .update_upgrade_owned(true, &mut fixture)
            .expect("update upgrade after completion"),
        UpdateSleepTime::Forever
    );
}

#[test]
fn oriented_structure_footprint_rejects_mine_off_structure_center() {
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let stores = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        crate::system::engine_stores::with_active_stores(&stores, oriented_footprint_body)
    });
}

fn oriented_footprint_body() {
    // GenerateMinefieldBehavior.cpp:183-197: oriented, shrunk mine footprint
    // vs the structure's oriented box, not structure-center-in-radius.
    let mut fixture = MinefieldFixture::new(98_134);
    let template = fixture.template.clone();
    let along = Coord3D::new(192.0, 192.0, 3.0);
    fixture.spawn_box_structure(along, 0.0);
    // 15 ft from the box center along its 20 ft half-length: under the box.
    assert!(matches!(
        fixture.place(fixture.id, &template, &Coord3D::new(207.0, 192.0, 3.0), 0.33),
        Err(BehaviorError::NoSpaceAvailable)
    ));
    // Same offset across a box rotated 90 degrees: clear of the footprint.
    let across = Coord3D::new(192.0, 320.0, 3.0);
    fixture.spawn_box_structure(across, std::f32::consts::FRAC_PI_2);
    assert!(
        fixture
            .place(fixture.id, &template, &Coord3D::new(207.0, 320.0, 3.0), 0.33)
            .is_ok()
    );
}

#[derive(Debug, Default)]
struct GenFxRecorder {
    mines_at_fx: std::sync::Mutex<Vec<usize>>,
}
impl crate::common::FXListManagerInterface for GenFxRecorder {
    fn do_fx_pos(&self, fx: crate::common::FXListId, _: &crate::common::Coord3D, _: Option<&glam::Mat4>) {
        assert_eq!(fx, game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("LegacyMineGenFX") as crate::common::FXListId);
        let mines = crate::object_manager::get_object_manager()
            .read()
            .expect("lock object manager for read")
            .get_object_count();
        self.mines_at_fx
            .lock()
            .expect("lock gen FX mine count recorder")
            .push(mines);
    }
    fn do_fx_obj(&self, _: crate::common::FXListId, _: crate::common::ThingId) {}
    fn do_fx_for_object(&self, _: crate::common::FXListId, _: &Object) {}
    fn do_fx_for_host_objects(&self, _: crate::common::FXListId, _: &crate::helpers::HostFxObjectPose, _: Option<&crate::helpers::HostFxObjectPose>) {}
}

#[test]
fn legacy_place_mines_plays_generation_fx_after_mines_exist() {
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let stores = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        crate::system::engine_stores::with_active_stores(&stores, legacy_gen_fx_body)
    });
}

fn legacy_gen_fx_body() {
    // GenerateMinefieldBehavior.cpp:431: FXList::doFXObj(m_genFX) runs after
    // every mine of the field has been created.
    let fixture = MinefieldFixture::new(98_135);
    {
        let mut guard = game_engine::common::thing::thing_factory::get_thing_factory()
            .expect("lock thing factory");
        let factory = guard.get_or_insert_with(ThingFactory::new);
        assert_eq!(factory.load_ini_text(&format!("Object {}\n KindOf = MINE\n Geometry = CYLINDER\n GeometryMajorRadius = 3.0\n GeometryMinorRadius = 3.0\n GeometryHeight = 1.0\nEnd\n", fixture.template)), 1);
    }
    let owner = fixture
        .factory
        .get_object(fixture.id)
        .expect("legacy fixture owner in factory")
        .get_base_object()
        .expect("legacy fixture base object");
    crate::object::registry::OBJECT_REGISTRY.register_object(fixture.id, &owner);
    let recorder = Arc::new(GenFxRecorder::default());
    assert!(crate::helpers::register_fx_list_manager(recorder.clone()));
    let mut behavior = fixture.behavior(false);
    let mut data = behavior.config.handle().write();
    (&mut *data as &mut dyn std::any::Any)
        .downcast_mut::<GenerateMinefieldBehaviorModuleData>()
        .expect("GenerateMinefieldBehaviorModuleData downcast")
        .generation_fx = Some("LegacyMineGenFX".into());
    drop(data);
    behavior.place_mines().expect("legacy place_mines");
    let mines = behavior.get_mine_list();
    assert!(!mines.is_empty(), "legacy path creates real mines");
    assert_eq!(
        *recorder
            .mines_at_fx
            .lock()
            .expect("lock gen FX mine count recorder"),
        vec![mines.len()],
        "gen FX fires once, after all mines exist"
    );
}
