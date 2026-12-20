use super::*;
use crate::common::types::DefaultThingTemplate;
use crate::helpers::TheGameLogic;
use crate::modules::{ContainModuleInterface, PhysicsBehavior};
use crate::object::behavior::{FloatUpdate, LifetimeUpdate, LifetimeUpdateModuleData};
use crate::object::drawable::{Drawable, DrawableExt, DrawableType};
use crate::object_creation_list::{GameLogicContext, TerrainLogicContext, ThingFactoryContext};
use crate::player::{Player, PlayerType, ThePlayerList};
use crate::team::{Team, TeamPrototype, TheTeamFactory};
use generals_sim::object::float_update::FloatUpdateModuleData;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

struct TestLogic;
impl GameLogicContext for TestLogic {
    fn get_frame(&self) -> UnsignedInt {
        0
    }
    fn random_value(&self, lo: Int, _hi: Int) -> Int {
        lo
    }
    fn random_value_real(&self, lo: Real, _hi: Real) -> Real {
        lo
    }
    fn set_object_lifetime(&self, object: &Arc<RwLock<Object>>, min: u32, max: u32) {
        let _ = object.read().unwrap().with_update_behavior_downcast::<
            LifetimeUpdate,
            _,
            _,
        >("LifetimeUpdate", |module| {
            module.set_lifetime_range_at(self.get_frame(), min, max, |lo, hi| {
                self.random_value(lo, hi)
            });
        });
    }
}

struct TestTerrain;
impl TerrainLogicContext for TestTerrain {
    fn get_ground_height(&self, _x: Real, _y: Real) -> Real {
        0.0
    }
    fn get_layer_height(&self, _x: Real, _y: Real, _layer: PathfindLayerEnum) -> Real {
        0.0
    }
    fn get_highest_layer_for_destination(&self, _pos: &Coord3D) -> PathfindLayerEnum {
        PathfindLayerEnum::Ground
    }
    fn is_underwater(
        &self,
        _x: Real,
        _y: Real,
        _water_z: &mut Real,
        _terrain_z: &mut Real,
    ) -> Bool {
        false
    }
    fn flatten_terrain(&self, _object: &Object) {}
    fn find_closest_edge_point(&self, pos: &Coord3D) -> Coord3D {
        *pos
    }
}

static TEST_LOGIC: TestLogic = TestLogic;
static TEST_TERRAIN: TestTerrain = TestTerrain;
pub(super) static TEST_GLOBALS: Mutex<()> = Mutex::new(());
static NEXT_OBJECT_ID: AtomicU32 = AtomicU32::new(80_000);

#[derive(Debug)]
struct RecordingPhysics {
    extra_friction: Arc<Mutex<Real>>,
    ignore_id: Arc<Mutex<ObjectID>>,
    allow_to_fall: Arc<Mutex<bool>>,
    vel: Vec3D,
}

impl PhysicsBehavior for RecordingPhysics {
    fn update(&mut self, _dt: f32) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn get_velocity(&self) -> Vec3D {
        self.vel
    }
    fn set_velocity(&mut self, velocity: &Vec3D) {
        self.vel = *velocity;
    }
    fn is_on_ground(&self) -> bool {
        true
    }
    fn apply_force(&mut self, _force: &Vec3D) {}
    fn set_extra_friction(&mut self, friction: Real) {
        *self.extra_friction.lock().unwrap() = friction;
    }
    fn set_ignore_collisions_with(&mut self, obj_id: ObjectID) {
        *self.ignore_id.lock().unwrap() = obj_id;
    }
    fn get_ignore_collisions_with(&self) -> ObjectID {
        *self.ignore_id.lock().unwrap()
    }
    fn set_allow_to_fall(&mut self, allow: bool) {
        *self.allow_to_fall.lock().unwrap() = allow;
    }
    fn get_allow_to_fall(&self) -> bool {
        *self.allow_to_fall.lock().unwrap()
    }
}

#[derive(Clone, Copy)]
pub(super) struct FactoryOptions {
    pub(super) attach_float: bool,
    pub(super) attach_lifetime: bool,
    pub(super) attach_physics: bool,
    pub(super) attach_drawable: bool,
    pub(super) attach_debris_draw: bool,
    pub(super) kind_of_structure: bool,
    pub(super) register: bool,
    /// Also track in GameLogic.objects so destroyObject sets OBJECT_STATUS_DESTROYED.
    pub(super) register_logic: bool,
    /// C++ ThingFactory objects always own an ExperienceTracker.
    pub(super) attach_experience: bool,
    pub(super) trainable: bool,
    pub(super) attach_contain: bool,
}

impl Default for FactoryOptions {
    fn default() -> Self {
        Self {
            attach_float: false,
            attach_lifetime: false,
            attach_physics: false,
            attach_drawable: false,
            attach_debris_draw: false,
            kind_of_structure: false,
            register: false,
            register_logic: false,
            attach_experience: false,
            trainable: false,
            attach_contain: false,
        }
    }
}

pub(super) struct TestFactory {
    options: FactoryOptions,
    pub(super) extra_friction: Arc<Mutex<Real>>,
    ignore_id: Arc<Mutex<ObjectID>>,
    allow_to_fall: Arc<Mutex<bool>>,
    pub(super) created: Mutex<Vec<Arc<RwLock<Object>>>>,
}

impl TestFactory {
    pub(super) fn new(options: FactoryOptions) -> Self {
        Self {
            options,
            extra_friction: Arc::new(Mutex::new(0.0)),
            ignore_id: Arc::new(Mutex::new(INVALID_ID)),
            allow_to_fall: Arc::new(Mutex::new(false)),
            created: Mutex::new(Vec::new()),
        }
    }
}

impl Drop for TestFactory {
    fn drop(&mut self) {
        let ids: Vec<ObjectID> = if let Ok(created) = self.created.lock() {
            created
                .iter()
                .filter_map(|obj| obj.read().ok().map(|guard| guard.get_id()))
                .collect()
        } else {
            Vec::new()
        };
        for id in &ids {
            crate::object::registry::OBJECT_REGISTRY.unregister_object(*id);
            if self.options.register_logic {
                let _ = TheGameLogic::destroy_object_by_id(*id);
            }
        }
        if self.options.register_logic {
            if let Ok(mut logic) = crate::system::game_logic::get_game_logic().lock() {
                let _ = logic.cleanup_dead_objects();
            }
        }
    }
}

impl ThingFactoryContext for TestFactory {
    fn find_object(&self, id: ObjectID) -> Option<Arc<RwLock<Object>>> {
        crate::object::registry::OBJECT_REGISTRY.get_object(id)
    }

    fn find_template(&self, name: &str) -> Option<Arc<dyn crate::common::ThingTemplate>> {
        Some(Arc::new(DefaultThingTemplate::new(name.to_string())))
    }

    fn new_object(
        &self,
        template: Arc<dyn crate::common::ThingTemplate>,
        team: &Arc<RwLock<Team>>,
    ) -> Result<Arc<RwLock<Object>>, GameError> {
        // Constructors may mutate membership on the canonical team.
        // Fail without blocking if an OCL caller retained a team guard.
        drop(
            team.try_write()
                .expect("OCL factory must receive an unlocked team"),
        );
        let id = NEXT_OBJECT_ID.fetch_add(1, Ordering::SeqCst);
        let mut obj = Object::new_test(id, 100.0);
        obj.set_team(Some(Arc::clone(team)))
            .expect("created object's canonical team");
        if self.options.attach_contain {
            obj.set_contain(Some(Arc::new(Mutex::new(TestOclContain {
                valid: true,
                contained: Vec::new(),
            }))));
        }
        if self.options.kind_of_structure {
            let mut tmpl = DefaultThingTemplate::new(template.get_name().to_string());
            tmpl.add_kind_of(KindOf::Structure);
            obj.set_template_for_test(Arc::new(tmpl));
        }
        if self.options.attach_physics {
            obj.set_physics(Some(Arc::new(Mutex::new(RecordingPhysics {
                extra_friction: Arc::clone(&self.extra_friction),
                ignore_id: Arc::clone(&self.ignore_id),
                allow_to_fall: Arc::clone(&self.allow_to_fall),
                vel: Vec3D::ZERO,
            }))));
        }
        if self.options.attach_drawable || self.options.attach_debris_draw {
            let mut drawable =
                Drawable::new(id, id, "TestModel".to_string(), DrawableType::Static);
            if self.options.attach_debris_draw {
                drawable.attach_w3d_debris_draw();
            }
            obj.set_drawable(Some(Arc::new(RwLock::new(drawable))));
        }
        if self.options.attach_experience {
            obj.attach_experience_tracker_for_test(self.options.trainable);
        }
        let arc = Arc::new(RwLock::new(obj));
        if self.options.register {
            crate::object::registry::OBJECT_REGISTRY.register_object(id, &arc);
        }
        if self.options.register_logic {
            let _ = TheGameLogic::register_object(Arc::clone(&arc));
        }
        if self.options.attach_float {
            let data = game_engine::common::thing::module::ModuleDataHandle::new(
                FloatUpdateModuleData::default(),
            );
            let float_update =
                FloatUpdate::new_with_module_data(Arc::clone(&arc), data).expect("FloatUpdate::new");
            arc.write()
                .unwrap()
                .push_behavior_module_for_test(Arc::new(Mutex::new(float_update)));
        }
        if self.options.attach_lifetime {
            let data = game_engine::common::thing::module::ModuleDataHandle::new(
                LifetimeUpdateModuleData::default(),
            );
            let lifetime =
                LifetimeUpdate::new(Arc::clone(&arc), data).expect("LifetimeUpdate::new");
            arc.write()
                .unwrap()
                .push_behavior_module_for_test(Arc::new(Mutex::new(lifetime)));
        }
        self.created.lock().unwrap().push(Arc::clone(&arc));
        Ok(arc)
    }
}

pub(super) fn test_ctx<'a>(factory: &'a TestFactory) -> CreationContext<'a> {
    CreationContext {
        game_logic: &TEST_LOGIC,
        thing_factory: factory,
        terrain_logic: &TEST_TERRAIN,
    }
}

pub(super) fn test_ctx_with_terrain<'a>(
    factory: &'a TestFactory,
    terrain: &'a dyn TerrainLogicContext,
) -> CreationContext<'a> {
    CreationContext {
        game_logic: &TEST_LOGIC,
        thing_factory: factory,
        terrain_logic: terrain,
    }
}

pub(super) struct LayeredTerrain {
    pub(super) layer: PathfindLayerEnum,
    pub(super) height: Real,
}

impl TerrainLogicContext for LayeredTerrain {
    fn get_ground_height(&self, _x: Real, _y: Real) -> Real {
        self.height
    }
    fn get_layer_height(&self, _x: Real, _y: Real, _layer: PathfindLayerEnum) -> Real {
        self.height
    }
    fn get_highest_layer_for_destination(&self, _pos: &Coord3D) -> PathfindLayerEnum {
        self.layer
    }
    fn is_underwater(
        &self,
        _x: Real,
        _y: Real,
        _water_z: &mut Real,
        _terrain_z: &mut Real,
    ) -> Bool {
        false
    }
    fn flatten_terrain(&self, _object: &Object) {}
    fn find_closest_edge_point(&self, pos: &Coord3D) -> Coord3D {
        *pos
    }
}

pub(super) struct SpyFlattenTerrain {
    pub(super) flatten_count: std::sync::atomic::AtomicUsize,
}

impl TerrainLogicContext for SpyFlattenTerrain {
    fn get_ground_height(&self, _x: Real, _y: Real) -> Real {
        12.0
    }
    fn get_layer_height(&self, _x: Real, _y: Real, _layer: PathfindLayerEnum) -> Real {
        12.0
    }
    fn get_highest_layer_for_destination(&self, _pos: &Coord3D) -> PathfindLayerEnum {
        PathfindLayerEnum::Ground
    }
    fn is_underwater(
        &self,
        _x: Real,
        _y: Real,
        _water_z: &mut Real,
        _terrain_z: &mut Real,
    ) -> Bool {
        false
    }
    fn flatten_terrain(&self, _object: &Object) {
        self.flatten_count
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn find_closest_edge_point(&self, pos: &Coord3D) -> Coord3D {
        *pos
    }
}

pub(super) struct UnderwaterTerrain {
    pub(super) water_z: Real,
}

impl TerrainLogicContext for UnderwaterTerrain {
    fn get_ground_height(&self, _x: Real, _y: Real) -> Real {
        0.0
    }
    fn get_layer_height(&self, _x: Real, _y: Real, _layer: PathfindLayerEnum) -> Real {
        0.0
    }
    fn get_highest_layer_for_destination(&self, _pos: &Coord3D) -> PathfindLayerEnum {
        PathfindLayerEnum::Ground
    }
    fn is_underwater(
        &self,
        _x: Real,
        _y: Real,
        water_z: &mut Real,
        terrain_z: &mut Real,
    ) -> Bool {
        *water_z = self.water_z;
        *terrain_z = 0.0;
        true
    }
    fn flatten_terrain(&self, _object: &Object) {}
    fn find_closest_edge_point(&self, pos: &Coord3D) -> Coord3D {
        *pos
    }
}

pub(super) fn ensure_neutral_player_with_team() -> Arc<RwLock<Team>> {
    let neutral = {
        let __player_list_arc = ThePlayerList();
    let mut list = __player_list_arc.write().expect("player list");
        if let Some(neutral) = list.get_neutral_player() {
            neutral
        } else {
            let mut player = Player::new(0);
            player.set_player_type(PlayerType::Neutral, false);
            let neutral = Arc::new(RwLock::new(player));
            list.add_player(Arc::clone(&neutral));
            neutral
        }
    };
    // The production OCL resolves the default team through TeamFactory.
    // Release player borrows before admission: the factory resolves its owner.
    let previous = neutral.read().expect("neutral player").get_default_team();
    if let Some(team) = previous {
        let team_id = team.read().expect("default team").get_id();
        let published_team_factory = TheTeamFactory();
        let canonical = published_team_factory
            .lock()
            .expect("team factory")
            .instances()
            .find_by_id(team_id);
        if canonical
            .as_ref()
            .is_some_and(|entry| Arc::ptr_eq(entry, &team))
        {
            return team;
        }
    }
    let published_team_factory = TheTeamFactory();
    let team = published_team_factory
        .lock()
        .expect("team factory")
        .create_team_on_prototype_with_id(
            &TeamPrototype::new(AsciiString::from("teamOclNeutral")),
            9_001,
        )
        .expect("canonical neutral team");
    neutral
        .write()
        .expect("neutral player")
        .set_default_team(Some(Arc::clone(&team)));
    team
}

pub(super) fn object_nugget(name: &str) -> GenericObjectCreationNugget {
    let mut nugget = GenericObjectCreationNugget::default();
    nugget.names = vec![name.to_string()];
    nugget.name_are_objects = true;
    nugget.debris_to_generate = 1;
    nugget
}

pub(super) fn debris_nugget(model: &str) -> GenericObjectCreationNugget {
    let mut nugget = GenericObjectCreationNugget::default();
    nugget.names = vec![model.to_string()];
    nugget.name_are_objects = false;
    nugget.debris_to_generate = 1;
    nugget
}

#[derive(Debug)]
struct TestOclContain {
    valid: bool,
    contained: Vec<ObjectID>,
}

impl ContainModuleInterface for TestOclContain {
    fn can_contain(&self, _object_id: ObjectID) -> bool {
        self.valid
    }
    fn contain_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        if !self.valid {
            return Err("container rejected object".into());
        }
        self.contained.push(object_id);
        Ok(())
    }
    fn release_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.contained.retain(|id| *id != object_id);
        Ok(())
    }
    fn get_contained_objects(&self) -> std::borrow::Cow<'_, [ObjectID]> {
        std::borrow::Cow::Borrowed(&self.contained)
    }
    fn get_contained_count(&self) -> usize {
        self.contained.len()
    }
    fn get_max_capacity(&self) -> usize {
        if self.valid { 1 } else { 0 }
    }
    fn is_valid_container_for(&self, _obj: &Object, _check_capacity: bool) -> bool {
        self.valid
    }
}

pub(super) fn source_with_optional_contain(valid: Option<bool>, hidden: bool) -> Object {
    let id = NEXT_OBJECT_ID.fetch_add(1, Ordering::SeqCst);
    let mut source = Object::new_test(id, 100.0);
    if let Some(valid) = valid {
        source.set_contain(Some(Arc::new(Mutex::new(TestOclContain {
            valid,
            contained: Vec::new(),
        }))));
    }
    if hidden {
        let mut drawable = Drawable::new(id, id, "OclSrc".to_string(), DrawableType::Static);
        let _ = drawable.set_drawable_hidden(true);
        source.set_drawable(Some(Arc::new(RwLock::new(drawable))));
    }
    source
}

pub(super) fn register_dummy_for_team_control() -> ObjectID {
    let dummy_id = NEXT_OBJECT_ID.fetch_add(1, Ordering::SeqCst);
    let dummy = Arc::new(RwLock::new(Object::new_test(dummy_id, 1.0)));
    crate::object::registry::OBJECT_REGISTRY.register_object(dummy_id, &dummy);
    dummy_id
}

pub(super) fn source_with_live_player(defeated: bool) -> Object {
    let __player_list_arc = ThePlayerList();
        let list_index = __player_list_arc.read()
        .expect("player list")
        .get_player_count() as i32;
    let mut player = Player::new(list_index);
    ThePlayerList()
        .write()
        .expect("player list")
        .add_player(Arc::new(RwLock::new(player)));

    let team = Arc::new(RwLock::new(Team::new(
        AsciiString::from("teamOclRequiresLive"),
        9_200 + list_index as u32,
    )));
    team.write()
        .unwrap()
        .set_controlling_player_id(Some(list_index as u32));

    let id = NEXT_OBJECT_ID.fetch_add(1, Ordering::SeqCst);
    let mut source = Object::new_test(id, 100.0);
    source.set_team(Some(team)).unwrap();
    // Object::setTeam redirects an already defeated owner to neutral.
    // Model a live admitted owner becoming defeated before the OCL fires.
    source
        .with_controlling_player_mut(|player| player.set_defeated(defeated))
        .expect("source owner admitted");
    assert_eq!(source.get_controlling_player_id(), Some(list_index as u32));
    assert_eq!(
        source.with_controlling_player(|player| player.is_player_active()),
        Some(!defeated)
    );
    source
}
