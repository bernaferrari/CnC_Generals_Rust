//! Object Factory - Creates and manages the complete object hierarchy
//!
//! This factory is responsible for creating the appropriate object types
//! (Unit, Structure, Projectile, SimpleObject) based on templates and
//! managing their lifecycle according to the C++ implementation.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use game_engine::common::thing::module::ModuleDataHandle;

use crate::common::*;
use crate::common::{DefaultThingTemplate, ThingTemplate};
use crate::error::GameLogicError as GameError;
use crate::helpers::{TheGameLogic, TheThingFactory, get_game_logic_random_value};
use crate::object::drawable::{Drawable, DrawableExt, DrawableType};
use crate::object::simple_object::{SimpleObject, SimpleObjectExt};
use crate::object::structure::{Structure, StructureExt};
use crate::object::unit::{Unit, UnitAIUpdate, UnitExt};
use crate::object::update::{
    AIUpdateModuleData, AssaultTransportAIUpdate,
    AssaultTransportAIUpdateModuleData, ChinookAIUpdate,
    ChinookAIUpdateModuleData, DeliverPayloadAIUpdate, DeliverPayloadAIUpdateModuleData,
    DeployStyleAIUpdate, DeployStyleAIUpdateModuleData, DozerAIUpdate,
    DozerAIUpdateModuleData, HackInternetAIUpdate,
    HackInternetAIUpdateModuleData, JetAIUpdate, JetAIUpdateModuleData, RailedTransportAIUpdate,
    RailedTransportAIUpdateModuleData, SupplyTruckAIUpdateModuleData,
    TransportAIUpdate, TransportAIUpdateModuleData, WanderAIUpdate, WanderAIUpdateModuleData,
    WorkerAIUpdateModuleData,
};
use crate::object::{self, Object, ObjectID};
use crate::object::object_lifecycle::ObjectAssembly;
use crate::player::PlayerIndex;
#[cfg(feature = "allow_surrender")]
use crate::pow_truck_ai_update::{
    POWTruckAIUpdate, POWTruckAIUpdateData, POWTruckAIUpdateModuleData,
};
use crate::supply_system::{
    SupplyTruckAIUpdate, SupplyTruckAIUpdateData, WorkerAIUpdate, WorkerAIUpdateData,
};
use crate::team::Team;
use crate::weapon::WeaponTemplate;
use game_engine::common::thing::module::{
    Module, ModuleData, ModuleInterfaceType, ModuleType, Thing as ModuleThing,
};
use game_engine::common::thing::module_factory::{
    ModuleFactory, get_module_factory, init_module_factory,
};
use log::warn;

#[path = "factory_ai.rs"]
pub(super) mod factory_ai;

/// Unified object wrapper that can hold any object type
pub enum GameObjectInstance {
    /// Owned by the factory registry (borrow via get_object / get_object_mut).
    Unit(Unit),
    /// Owned by the factory registry (borrow via get_object_mut).
    Structure(Structure),
    /// Owned by the factory registry (borrow via get_object_mut).
    SimpleObject(SimpleObject),
    /// Base entry retains its admitted object until factory retirement.
    BaseObject {
        object_id: ObjectID,
        base_object: Arc<RwLock<Object>>,
    },
    /// Projectile classification and exact owner survive canonical lookup retirement.
    Projectile {
        object_id: ObjectID,
        base_object: Arc<RwLock<Object>>,
    },
}

impl std::fmt::Debug for GameObjectInstance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GameObjectInstance::Unit(_) => f.write_str("GameObjectInstance::Unit(..)"),
            GameObjectInstance::Structure(_) => f.write_str("GameObjectInstance::Structure(..)"),
            GameObjectInstance::SimpleObject(_) => {
                f.write_str("GameObjectInstance::SimpleObject(..)")
            }
            GameObjectInstance::BaseObject { object_id, .. } => {
                write!(f, "GameObjectInstance::BaseObject({object_id})")
            }
            GameObjectInstance::Projectile { object_id, .. } => {
                write!(f, "GameObjectInstance::Projectile({object_id})")
            }
        }
    }
}

impl GameObjectInstance {
    /// Get the base object reference
    pub fn get_base_object(&self) -> Option<Arc<RwLock<Object>>> {
        match self {
            GameObjectInstance::Unit(unit) => unit.base_object(),
            GameObjectInstance::Structure(structure) => structure.base_object(),
            GameObjectInstance::SimpleObject(simple_object) => simple_object.base_object(),
            GameObjectInstance::BaseObject {
                object_id,
                base_object,
            }
            | GameObjectInstance::Projectile {
                object_id,
                base_object,
            } => (*object_id != INVALID_ID).then(|| Arc::clone(base_object)),
        }
    }

    /// Get object ID
    pub fn get_id(&self) -> ObjectID {
        match self {
            GameObjectInstance::BaseObject { object_id, .. }
            | GameObjectInstance::Projectile { object_id, .. } => *object_id,
            _ => self
                .get_base_object()
                .and_then(|arc| arc.read().ok().map(|guard| guard.get_id()))
                .unwrap_or(INVALID_ID),
        }
    }

    /// Update the object for one frame

    /// Check if this object is of a specific type
    pub fn is_unit(&self) -> bool {
        matches!(self, GameObjectInstance::Unit(_))
    }

    pub fn is_structure(&self) -> bool {
        matches!(self, GameObjectInstance::Structure(_))
    }

    pub fn is_projectile(&self) -> bool {
        match self {
            Self::Projectile { .. } => true,
            Self::BaseObject { .. } => false,
            // Preserve unusual authored combinations: a vehicle/structure
            // classification can also carry KINDOF_PROJECTILE.
            _ => self
                .get_base_object()
                .and_then(|object| {
                    object
                        .read()
                        .ok()
                        .map(|object| object.is_kind_of(KindOf::Projectile))
                })
                .unwrap_or(false),
        }
    }

    fn object_type(&self) -> ObjectType {
        match self {
            Self::Unit(_) => ObjectType::Unit,
            Self::Structure(_) => ObjectType::Structure,
            Self::SimpleObject(_) => ObjectType::SimpleObject,
            Self::BaseObject { .. } => ObjectType::BaseObject,
            Self::Projectile { .. } => ObjectType::Projectile,
        }
    }

    pub fn is_simple_object(&self) -> bool {
        matches!(self, GameObjectInstance::SimpleObject(_))
    }
}

// Object creation flags (moved to generals_game_domain::primitives under
// hq-z1ahpj.1; re-exported so `gamelogic::object::object_factory::X` keeps
// resolving for logic-side users)
pub use generals_game_domain::primitives::ObjectCreationFlags;

/// Object Factory responsible for creating all game objects
pub struct ObjectFactory {
    /// Registry of all created objects
    object_registry: HashMap<ObjectID, GameObjectInstance>,

    /// Template cache for performance
    template_cache: HashMap<String, Arc<dyn ThingTemplate>>,

    /// Weapon template cache
    #[allow(dead_code)]
    weapon_template_cache: HashMap<String, Arc<WeaponTemplate>>,

    /// Objects to be destroyed at end of frame
    destruction_queue: Vec<ObjectID>,

    /// Creation statistics
    total_objects_created: u32,
    total_objects_destroyed: u32,

    /// Memory pool statistics
    pool_stats: HashMap<ObjectType, PoolStats>,

    /// Receiving module catalog owned by this factory's world. Standalone
    /// harness factories retain an empty detached slot rather than resolving a
    /// published world's catalog at object birth.
    module_factory_slot: Arc<parking_lot::Mutex<Option<ModuleFactory>>>,
}

impl std::fmt::Debug for ObjectFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjectFactory")
            .field("objects", &self.object_registry.len())
            .field("total_objects_created", &self.total_objects_created)
            .field("total_objects_destroyed", &self.total_objects_destroyed)
            .finish_non_exhaustive()
    }
}

/// Memory pool statistics
#[derive(Debug, Clone, Default)]
pub struct PoolStats {
    pub allocated: u32,
    pub in_use: u32,
    pub peak_usage: u32,
}

impl ObjectFactory {
    /// Create a new ObjectFactory
    pub fn new() -> Self {
        Self::with_module_factory_slot(Arc::new(parking_lot::Mutex::new(None)))
    }

    /// Create the object factory bound to its receiving module catalog slot.
    /// The slot is shared with the world's CommonServices, so descriptor
    /// registration and object construction observe the same catalog owner.
    pub(crate) fn with_module_factory_slot(
        module_factory_slot: Arc<parking_lot::Mutex<Option<ModuleFactory>>>,
    ) -> Self {
        ObjectFactory {
            object_registry: HashMap::new(),
            template_cache: HashMap::new(),
            weapon_template_cache: HashMap::new(),
            destruction_queue: Vec::new(),
            total_objects_created: 0,
            total_objects_destroyed: 0,
            pool_stats: HashMap::new(),
            module_factory_slot,
        }
    }

    /// Clear runtime construction state while retaining this factory as the
    /// same receiving owner. ObjectManager::reset replaces factory contents;
    /// it must not sever a world-shared factory handle.
    pub(crate) fn reset_runtime(&mut self) {
        self.object_registry.clear();
        self.template_cache.clear();
        self.weapon_template_cache.clear();
        self.destruction_queue.clear();
        self.total_objects_created = 0;
        self.total_objects_destroyed = 0;
        self.pool_stats.clear();
    }

    /// Create object from template
    pub fn create_object(
        &mut self,
        template_name: &str,
        position: Coord3D,
        team: Option<Arc<RwLock<Team>>>,
        flags: ObjectCreationFlags,
    ) -> Result<ObjectID, Box<dyn std::error::Error + Send + Sync>> {
        self.create_object_with_status(
            template_name,
            position,
            team,
            flags,
            ObjectStatusMaskType::NONE,
        )
    }

    /// C++ `friend_createObject(tmplate, statusBits, team)` — caller bits are
    /// on the object before `CreateModuleInterface::onCreate`.
    pub fn create_object_with_status(
        &mut self,
        template_name: &str,
        position: Coord3D,
        team: Option<Arc<RwLock<Team>>>,
        flags: ObjectCreationFlags,
        extra_status: ObjectStatusMaskType,
    ) -> Result<ObjectID, Box<dyn std::error::Error + Send + Sync>> {
        self.create_object_with_status_and_borrowed_head(
            template_name,
            position,
            team,
            flags,
            extra_status,
            None,
        )
    }

    pub(crate) fn create_object_with_status_and_borrowed_head(
        &mut self,
        template_name: &str,
        position: Coord3D,
        team: Option<Arc<RwLock<Team>>>,
        flags: ObjectCreationFlags,
        extra_status: ObjectStatusMaskType,
        borrowed_head: Option<&mut Object>,
    ) -> Result<ObjectID, Box<dyn std::error::Error + Send + Sync>> {
        self.create_object_inner(
            template_name,
            position,
            team,
            flags,
            extra_status,
            true,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            borrowed_head,
        )
    }

    /// Prepare an installed object in this factory without singleton admission.
    /// The application supplies native onCreate/admission services separately.
    pub fn prepare_object(
        &mut self,
        game_logic: &mut crate::system::game_logic::GameLogic,
        template: Arc<dyn ThingTemplate>,
        position: Coord3D,
        team: Option<Arc<RwLock<Team>>>,
        flags: ObjectCreationFlags,
    ) -> Result<ObjectID, Box<dyn std::error::Error + Send + Sync>> {
        let name = template.get_name().to_string();
        self.template_cache.insert(name.clone(), template);
        let module_world = game_logic.owning_world_services();
        let module_catalog = module_world
            .as_ref()
            .map(|services| services.common().module_factory.lock());
        let module_factory = module_catalog
            .as_ref()
            .and_then(|catalog| catalog.as_ref());
        let object_id = game_logic.allocate_object_id();
        let birth_frame = game_logic.get_frame();
        let object_world = game_logic.owned_object_world();
        let player_list = game_logic.owned_player_list();
        let id = self.create_object_inner(
            &name,
            position,
            team,
            flags | ObjectCreationFlags::NO_DRAWABLE,
            ObjectStatusMaskType::NONE,
            false,
            Some(object_id),
            Some(birth_frame),
            None,
            None,
            module_factory,
            object_world,
            player_list,
            None,
            Some(game_logic.cave_system_mut()),
            None,
        )?;
        let owner = self
            .get_object(id)
            .and_then(|slot| slot.get_base_object())
            .ok_or("prepared Object absent during identity admission")?;
        game_logic.track_object_in_update_list(owner)?;
        Ok(id)
    }

    /// Ordinary native birth consumes the driving GameLogic identity once.
    /// Construction only pins the supplied team; membership callbacks are an
    /// explicit admission phase after every installed interface exists.
    pub(crate) fn prepare_object_owned(
        &mut self,
        game_logic: &mut crate::system::game_logic::GameLogic,
        template: Arc<dyn ThingTemplate>,
        position: Coord3D,
        team: Option<Arc<RwLock<Team>>>,
        flags: ObjectCreationFlags,
        lookup: &mut crate::locomotor::LocomotorTemplateLookup<'_>,
        body_definitions: Arc<crate::object::body::active_body::BodyDefinitionCatalog>,
        module_factory: &ModuleFactory,
        repulsors_enabled: Option<bool>,
    ) -> Result<ObjectID, Box<dyn std::error::Error + Send + Sync>> {
        let name = template.get_name().to_string();
        self.template_cache.insert(name.clone(), template);
        let object_id = game_logic.allocate_object_id();
        let birth_frame = game_logic.get_frame();
        let object_world = game_logic.owned_object_world();
        let player_list = game_logic.owned_player_list();
        let id = self.create_object_inner(
            &name,
            position,
            team,
            flags | ObjectCreationFlags::NO_DRAWABLE,
            ObjectStatusMaskType::NONE,
            false,
            Some(object_id),
            Some(birth_frame),
            Some(lookup),
            Some(body_definitions),
            Some(module_factory),
            object_world,
            player_list,
            repulsors_enabled,
            Some(game_logic.cave_system_mut()),
            None,
        )?;
        let owner = self
            .get_object(id)
            .and_then(|slot| slot.get_base_object())
            .ok_or("prepared Object absent during identity admission")?;
        game_logic.track_object_in_update_list(owner)?;
        Ok(id)
    }

    /// Restore construction uses the saved identity from the start: cached
    /// module owners must never be assembled under a temporary allocated id.
    /// This factory is the detached receiving candidate, not a live overlay.
    pub(crate) fn prepare_saved_object(
        &mut self,
        template: Arc<dyn ThingTemplate>,
        object_id: ObjectID,
        lookup: &mut crate::locomotor::LocomotorTemplateLookup<'_>,
        body_definitions: Arc<crate::object::body::active_body::BodyDefinitionCatalog>,
        module_factory: &ModuleFactory,
        repulsors_enabled: Option<bool>,
    ) -> Result<ObjectID, Box<dyn std::error::Error + Send + Sync>> {
        if object_id == crate::common::INVALID_ID
            || object_id == ObjectID::MAX
            || self.object_registry.contains_key(&object_id)
        {
            return Err(format!("invalid or duplicate saved Object id {object_id}").into());
        }
        let name = template.get_name().to_string();
        self.template_cache.insert(name.clone(), template);
        self.create_object_inner(
            &name,
            Coord3D::ZERO,
            None,
            ObjectCreationFlags::NO_DRAWABLE,
            ObjectStatusMaskType::NONE,
            false,
            Some(object_id),
            // The original saved update wake is applied by Xfer.
            Some(0),
            Some(lookup),
            Some(body_definitions),
            Some(module_factory),
            None,
            None,
            repulsors_enabled,
            None,
            None,
        )
    }

    fn create_object_inner(
        &mut self,
        template_name: &str,
        position: Coord3D,
        team: Option<Arc<RwLock<Team>>>,
        flags: ObjectCreationFlags,
        extra_status: ObjectStatusMaskType,
        publish: bool,
        saved_id: Option<ObjectID>,
        mut module_birth_frame: Option<u32>,
        lookup: Option<&mut crate::locomotor::LocomotorTemplateLookup<'_>>,
        body_definitions: Option<Arc<crate::object::body::active_body::BodyDefinitionCatalog>>,
        module_factory: Option<&ModuleFactory>,
        mut cave_system: Option<crate::object::ObjectWorld>,
        mut owner_roster: Option<Arc<RwLock<crate::player::PlayerList>>>,
        repulsors_enabled: Option<bool>,
        caves: Option<&mut crate::system::cave_system::CaveSystem>,
        borrowed_head: Option<&mut Object>,
    ) -> Result<ObjectID, Box<dyn std::error::Error + Send + Sync>> {
        // Get template. C++ Object::Object immediately reselects the final
        // override and every subsequent module/data read uses that template.
        // The Rust-only wrapper/drawable seam must observe the same template;
        // retaining the originally supplied master here would split object
        // classification, wrapper construction, and draw module assembly from
        // the authoritative Object contents.
        let supplied_template = self.get_or_load_template(template_name)?;
        let template = supplied_template
            .constructor_final_override()
            .unwrap_or(supplied_template);

        // Determine object type from the constructor-effective template.
        let object_type = Self::determine_object_type(template.as_ref());

        // Allocate object ID
        let object_id = match saved_id {
            Some(id) => id,
            None => {
                let mut logic = crate::system::game_logic::get_game_logic()
                    .lock()
                    .map_err(|_| "Object creation identity owner poisoned")?;
                if let Some(prior_head) = borrowed_head.as_deref() {
                    let same_world = prior_head
                        .owning_world_services()
                        .zip(logic.owning_world_services())
                        .is_some_and(|(parent, receiving)| Arc::ptr_eq(&parent, &receiving));
                    if !same_world || !logic.contains_object_id(prior_head.get_id()) {
                        return Err("borrowed object does not belong to the receiving GameLogic".into());
                    }
                }
                if cave_system.is_none() {
                    cave_system = logic.owned_object_world();
                }
                if owner_roster.is_none() {
                    owner_roster = logic.owned_player_list();
                }
                module_birth_frame = Some(logic.get_frame());
                logic.allocate_object_id()
            }
        };
        if object_id == crate::common::INVALID_ID || self.object_registry.contains_key(&object_id) {
            return Err(format!("invalid or duplicate Object id {object_id}").into());
        }

        // Create base object first
        let mut status_mask = template.get_initial_object_status();
        status_mask |= extra_status;
        let authored_ai = template
            .get_behavior_module_info()
            .iter()
            .any(|entry| matches!(entry.name.as_str(), "AIUpdateInterface" | "DozerAIUpdate"));
        let prepare_ai = !flags.contains(ObjectCreationFlags::NO_AI)
            && (authored_ai || (lookup.is_none() && object_type == ObjectType::Unit));
        // C++ Object.cpp:419-429 caches an AI interface only from an authored
        // module. A supplied native constructor must not synthesize the legacy
        // Unit fallback when the template has no AI module.
        if lookup.is_some() && body_definitions.is_none() {
            return Err("native Object construction body definitions absent".into());
        }
        if lookup.is_some() && module_factory.is_none() {
            return Err("native Object construction module catalog absent".into());
        }
        // Compatibility births no longer select whichever world is published at
        // module construction time when this factory itself has a receiving
        // catalog. Detached legacy factories still carry an empty slot; their
        // remaining ambient fallback is isolated in object assembly and is not
        // used by world-owned ObjectManagers.
        let module_factory_slot = Arc::clone(&self.module_factory_slot);
        let receiving_module_catalog = module_factory_slot.lock();
        let module_factory = module_factory.or(receiving_module_catalog.as_ref());
        let base_object = Object::new_with_id_admission(
            template.clone(),
            object_id,
            status_mask,
            team.clone(),
            prepare_ai,
            if publish {
                ObjectAssembly::Compatibility
            } else {
                ObjectAssembly::Detached
            },
            lookup,
            body_definitions,
            module_factory,
            cave_system,
            owner_roster,
            module_birth_frame,
            repulsors_enabled,
            caves,
        )?;
        drop(receiving_module_catalog);

        // Set object ID and position
        {
            let mut obj_guard = base_object
                .write()
                .map_err(|e| format!("object write lock poisoned: {}", e))?;
            if publish {
                obj_guard.set_position(&position)?;
            } else {
                obj_guard.set_prepared_position(&position);
            }
        }

        // Register the base object with the global GameLogic singleton
        if publish {
            TheGameLogic::register_object_with_borrowed_head(base_object.clone(), borrowed_head)
                .map_err(|err| Box::new(err) as Box<dyn std::error::Error + Send + Sync>)?;
        }

        // new_with_id has already installed modules and run onObjectCreated,
        // before GameLogic admission, as in C++ Object.cpp:388-476.
        // C++ ThingFactory::newObject (ThingFactory.cpp:303-319): onCreate on
        // those same instances, then PartitionManager::registerObject (ghost,
        // collision, pathfinding), then initObject.
        if publish {
            base_object
                .write()
                .map_err(|e| format!("object write lock poisoned: {}", e))?
                .run_on_create();
            let mut logic = crate::system::game_logic::get_game_logic()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if flags.contains(ObjectCreationFlags::DEFER_CONSTRUCTION_FOOTPRINT) {
                logic.register_scaffold_with_partition(object_id, &base_object)?;
            } else {
                logic.register_object_with_partition(object_id, &base_object);
            }
            drop(logic);
            base_object
                .write()
                .map_err(|e| format!("object write lock poisoned: {}", e))?
                .init_object_after_create();
        }

        // Create appropriate specialized object
        let game_object =
            Self::wrap_object(object_type, object_id, &base_object, template.as_ref())?;

        // Create drawable if needed
        if !flags.contains(ObjectCreationFlags::NO_DRAWABLE) {
            self.create_drawable_for_object(object_id, template.as_ref(), &base_object)?;
        }

        self.record_constructed_object(object_id, object_type, game_object);
        Ok(object_id)
    }

    fn wrap_object(
        object_type: ObjectType,
        object_id: ObjectID,
        base_object: &Arc<RwLock<Object>>,
        template: &dyn ThingTemplate,
    ) -> Result<GameObjectInstance, Box<dyn std::error::Error + Send + Sync>> {
        let game_object = match object_type {
            ObjectType::Unit => GameObjectInstance::Unit(Unit::new(base_object.clone(), template)?),

            ObjectType::Structure => {
                let structure = Structure::new(base_object.clone(), template)?;
                GameObjectInstance::Structure(structure)
            }

            ObjectType::SimpleObject => {
                let simple_object = SimpleObject::new(base_object.clone(), template)?;
                GameObjectInstance::SimpleObject(simple_object)
            }

            ObjectType::BaseObject => GameObjectInstance::BaseObject {
                object_id,
                base_object: Arc::clone(base_object),
            },

            ObjectType::Projectile => GameObjectInstance::Projectile {
                object_id,
                base_object: Arc::clone(base_object),
            },
        };

        Ok(game_object)
    }

    fn record_constructed_object(
        &mut self,
        object_id: ObjectID,
        object_type: ObjectType,
        game_object: GameObjectInstance,
    ) {
        self.object_registry.insert(object_id, game_object);
        self.total_objects_created += 1;
        self.update_pool_stats(&object_type);
    }

    /// C++ ThingFactory::newObject creates under the driving GameLogic's
    /// provisional ID. The Rust factory wrapper is built once setID has run.
    pub(crate) fn assemble_core_restore(
        template: Arc<dyn ThingTemplate>,
        object_id: ObjectID,
        team: Arc<RwLock<Team>>,
        frame: u32,
        world: &Arc<crate::system::engine_stores::WorldServices>,
        caves: &mut crate::system::cave_system::CaveSystem,
    ) -> Result<Arc<RwLock<Object>>, Box<dyn std::error::Error + Send + Sync>> {
        let prepare_ai = Self::determine_object_type(template.as_ref()) == ObjectType::Unit
            || template
                .get_behavior_module_info()
                .iter()
                .any(|entry| matches!(entry.name.as_str(), "AIUpdateInterface" | "DozerAIUpdate"));
        let status = template.get_initial_object_status();
        let catalog = world.common().module_factory.lock();
        let actor = Object::new_with_id_admission(
            template,
            object_id,
            status,
            Some(team),
            prepare_ai,
            ObjectAssembly::CoreRestore,
            None,
            None,
            catalog.as_ref(),
            Some(crate::object::ObjectWorld::of(world)),
            Some(Arc::clone(world.players())),
            Some(frame),
            None,
            Some(caves),
        )?;
        actor
            .write()
            .map_err(|_| "restored Object lock poisoned")?
            .set_prepared_position(&Coord3D::ZERO);
        Ok(actor)
    }

    pub(crate) fn record_core_restored_object(
        &mut self,
        object_id: ObjectID,
        actor: &Arc<RwLock<Object>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.object_registry.contains_key(&object_id) {
            return Err(format!("factory already contains Object {object_id}").into());
        }
        let template = actor
            .read()
            .map_err(|_| "restored Object lock poisoned")?
            .get_template()
            .clone();
        let object_type = Self::determine_object_type(template.as_ref());
        let instance = Self::wrap_object(object_type, object_id, actor, template.as_ref())?;
        self.record_constructed_object(object_id, object_type, instance);
        Ok(())
    }

    /// Get object by ID
    pub fn get_object(&self, object_id: ObjectID) -> Option<&GameObjectInstance> {
        self.object_registry.get(&object_id)
    }

    /// Check entry using this factory's canonical objects, including a redirected
    /// Overlord payload. The compatibility registry never selects the child.
    pub fn can_enter_object(
        &self,
        passenger: &Object,
        target: &Object,
        source: crate::ai::CommandSourceType,
        mode: crate::action_manager::CanEnterType,
    ) -> bool {
        crate::action_manager::TheActionManager::can_enter_object_with_lookup(
            passenger,
            target,
            source,
            mode,
            &|id| {
                self.get_object(id)
                    .and_then(GameObjectInstance::get_base_object)
            },
        )
    }

    /// Get mutable object by ID
    pub fn get_object_mut(&mut self, object_id: ObjectID) -> Option<&mut GameObjectInstance> {
        self.object_registry.get_mut(&object_id)
    }

    /// Request canonical destruction; finalization remains at GameLogic's
    /// processDestroyList boundary. No object guard spans either callback phase.
    pub fn destroy_object(
        &mut self,
        game_logic: &mut crate::system::game_logic::GameLogic,
        object_id: ObjectID,
    ) {
        if self.object_registry.contains_key(&object_id) {
            game_logic.destroy_object(object_id);
            self.track_destroyed_object(object_id);
        }
    }

    /// The application adapter releases its factory guard before driving
    /// callbacks, then records only this bookkeeping after the request.
    pub(crate) fn track_destroyed_object(&mut self, object_id: ObjectID) {
        if self.object_registry.contains_key(&object_id)
            && !self.destruction_queue.contains(&object_id)
        {
            self.destruction_queue.push(object_id);
        }
    }

    /// Update all objects for one frame

    pub(crate) fn take_native_retiring_object(
        &mut self,
        object_id: ObjectID,
        owner: &Arc<RwLock<Object>>,
    ) -> Result<GameObjectInstance, String> {
        let actual = self
            .object_registry
            .get(&object_id)
            .and_then(|slot| slot.get_base_object())
            .ok_or("retiring factory object absent")?;
        if !Arc::ptr_eq(&actual, owner) {
            return Err("foreign retiring factory object".into());
        }
        let instance = self
            .object_registry
            .remove(&object_id)
            .expect("validated retiring entry");
        self.destruction_queue.retain(|id| *id != object_id);
        self.update_pool_stats_destroyed(&instance.object_type());
        self.total_objects_destroyed = self.total_objects_destroyed.wrapping_add(1);
        Ok(instance)
    }

    /// Retire factory wrappers only after the driving owner retires admission.
    /// The factory never unregisters lookup or finalizes gameplay objects.
    fn process_destruction_queue(&mut self, game_logic: &crate::system::game_logic::GameLogic) {
        let destroyed_ids = std::mem::take(&mut self.destruction_queue);
        for object_id in destroyed_ids {
            if game_logic.contains_object_id(object_id) {
                self.destruction_queue.push(object_id);
                continue;
            }
            if let Some(game_object) = self.object_registry.remove(&object_id) {
                self.update_pool_stats_destroyed(&game_object.object_type());
                self.total_objects_destroyed += 1;
            }
        }
    }

    pub(crate) fn instances(&self) -> impl Iterator<Item = &GameObjectInstance> {
        self.object_registry.values()
    }

    /// Get all objects of a specific type
    pub fn get_objects_by_type<F>(&self, type_check: F) -> Vec<ObjectID>
    where
        F: Fn(&GameObjectInstance) -> bool,
    {
        self.object_registry
            .iter()
            .filter(|(_, obj)| type_check(obj))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Get all units
    pub fn get_all_units(&self) -> Vec<ObjectID> {
        self.get_objects_by_type(|obj| obj.is_unit())
    }

    /// Get all structures
    pub fn get_all_structures(&self) -> Vec<ObjectID> {
        self.get_objects_by_type(|obj| obj.is_structure())
    }

    /// Get all projectiles
    pub fn get_all_projectiles(&self) -> Vec<ObjectID> {
        self.get_objects_by_type(|obj| obj.is_projectile())
    }

    /// Get statistics
    pub fn get_statistics(&self) -> ObjectFactoryStats {
        let mut stats = ObjectFactoryStats {
            total_objects: self.object_registry.len() as u32,
            total_created: self.total_objects_created,
            total_destroyed: self.total_objects_destroyed,
            units: 0,
            structures: 0,
            projectiles: 0,
            simple_objects: 0,
            pool_stats: self
                .pool_stats
                .iter()
                .map(|(kind, pool)| (kind.to_string(), pool.clone()))
                .collect(),
        };
        for object in self.object_registry.values() {
            stats.units += u32::from(object.is_unit());
            stats.structures += u32::from(object.is_structure());
            stats.projectiles += u32::from(object.is_projectile());
            stats.simple_objects += u32::from(object.is_simple_object());
        }
        stats
    }

    /// Reset this factory's objects in canonical C++ linked-list order.
    pub fn clear_all_objects(
        &mut self,
        game_logic: &mut crate::system::game_logic::GameLogic,
    ) -> Result<(), crate::system::game_logic::GameLogicError> {
        let admitted: Vec<_> = game_logic
            .get_all_object_ids()
            .iter()
            .copied()
            .filter(|id| self.object_registry.contains_key(id))
            .collect();
        for id in admitted {
            self.destroy_object(game_logic, id);
        }
        game_logic.cleanup_dead_objects()?;
        // Include wrappers whose canonical lifetime already ended elsewhere.
        let retired: Vec<_> = self.object_registry.keys().copied().collect();
        for id in retired {
            self.track_destroyed_object(id);
        }
        self.process_destruction_queue(game_logic);
        Ok(())
    }

    // Private helper methods

    fn get_or_load_template(
        &mut self,
        template_name: &str,
    ) -> Result<Arc<dyn ThingTemplate>, Box<dyn std::error::Error + Send + Sync>> {
        if let Some(template) = self.template_cache.get(template_name) {
            Ok(template.clone())
        } else {
            let template = TheThingFactory::find_master_template(template_name).ok_or_else(|| {
                Box::<dyn std::error::Error + Send + Sync>::from(GameError::Configuration(format!(
                    "Template not found: {}",
                    template_name
                )))
            })?;

            self.template_cache
                .insert(template_name.to_string(), template.clone());
            Ok(template)
        }
    }

    fn determine_object_type(template: &dyn ThingTemplate) -> ObjectType {
        if template.is_kind_of(KindOf::Vehicle)
            || template.is_kind_of(KindOf::Infantry)
            || template.is_kind_of(KindOf::Aircraft)
        {
            ObjectType::Unit
        } else if template.is_kind_of(KindOf::Structure) {
            ObjectType::Structure
        } else if template.is_kind_of(KindOf::Projectile) {
            ObjectType::Projectile
        } else if template.is_kind_of(KindOf::Crate)
            || template.is_kind_of(KindOf::ResourceNode)
            || template.is_kind_of(KindOf::TechBuilding)
        {
            ObjectType::SimpleObject
        } else {
            ObjectType::BaseObject
        }
    }

    fn create_drawable_for_object(
        &mut self,
        object_id: ObjectID,
        template: &dyn ThingTemplate,
        base_object: &Arc<RwLock<Object>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Create drawable based on template
        let model_name = template.get_model_name();
        let drawable_type = if template.is_kind_of(KindOf::Structure) {
            DrawableType::Static
        } else {
            DrawableType::Animated
        };

        let drawable_id = Drawable::allocate_drawable_id();
        let mut drawable = Drawable::new(
            drawable_id,
            object_id,
            model_name.to_string(),
            drawable_type,
        );
        // This legacy factory is still reached through a process singleton.
        // Capture its currently executing world once at creation; the retained
        // Drawable never resolves ambient state when weapon recoil fires.
        let visual_owner = crate::helpers::ClientVisualHandle::new(
            crate::system::engine_stores::active_services(),
        )
        .downgrade();
        drawable.bind_visual_owner(visual_owner);
        let drawable = Arc::new(RwLock::new(drawable));

        let _ = template.module_descriptors();

        let module_thing: Arc<dyn ModuleThing> =
            object::make_drawable_module_thing_handle(base_object, &drawable);
        let mut drawable_modules: Vec<(
            ModuleInterfaceType,
            AsciiString,
            AsciiString,
            ModuleDataHandle,
            Box<dyn Module>,
        )> = Vec::new();

        let mut install_drawable_modules = |factory: &ModuleFactory| {
            for entry in template.get_draw_module_info().iter() {
                let module_name = entry.name.clone();
                let module_data = entry.data.clone();
                let module_data_for_entry = module_data.clone();
                let interface_mask = entry.interface_flags();

                if draw_module_below_min_lod(&*module_data.read()) {
                    continue;
                }

                if factory.find_module_interface_mask(&module_name, ModuleType::Draw)
                    == ModuleInterfaceType::NONE
                {
                    warn!(
                        "Descriptor for draw module '{}' missing during drawable init (object {})",
                        module_name, object_id
                    );
                    continue;
                }

                match factory.new_module(
                    module_thing.clone(),
                    &module_name,
                    module_data,
                    ModuleType::Draw,
                ) {
                    Ok(module) => {
                        drawable_modules.push((
                            interface_mask,
                            module_name.clone(),
                            entry.module_tag.clone(),
                            module_data_for_entry,
                            module,
                        ));
                    }
                    Err(err) => warn!(
                        "Failed to instantiate draw module '{}' for object {}: {}",
                        module_name, object_id, err
                    ),
                }
            }

            for entry in template.get_client_update_module_info().iter() {
                let module_name = entry.name.clone();
                let module_data = entry.data.clone();
                let module_data_for_entry = module_data.clone();
                let interface_mask = entry.interface_flags();

                if factory.find_module_interface_mask(&module_name, ModuleType::ClientUpdate)
                    == ModuleInterfaceType::NONE
                {
                    warn!(
                        "Descriptor for client-update module '{}' missing during drawable init (object {})",
                        module_name, object_id
                    );
                    continue;
                }

                match factory.new_module(
                    module_thing.clone(),
                    &module_name,
                    module_data,
                    ModuleType::ClientUpdate,
                ) {
                    Ok(module) => {
                        drawable_modules.push((
                            interface_mask,
                            module_name.clone(),
                            entry.module_tag.clone(),
                            module_data_for_entry,
                            module,
                        ));
                    }
                    Err(err) => warn!(
                        "Failed to instantiate client-update module '{}' for object {}: {}",
                        module_name, object_id, err
                    ),
                }
            }
        };

        let mut installed = false;
        let has_receiving_catalog = {
            let receiving = self.module_factory_slot.lock();
            if let Some(factory) = receiving.as_ref() {
                install_drawable_modules(factory);
                installed = true;
            }
            receiving.is_some()
        };

        // Detached legacy factories have no receiving catalog. Preserve their
        // test-harness ambient fallback there only; a world-owned factory must
        // never cross into whichever world happens to be published.
        if !installed && !has_receiving_catalog {
            match get_module_factory() {
                Ok(factory_guard) => {
                    if let Some(factory) = factory_guard.as_ref() {
                        install_drawable_modules(factory);
                        installed = true;
                    }
                }
                Err(_) => warn!("Failed to lock ModuleFactory when creating draw modules"),
            }
        }

        if !installed && !has_receiving_catalog {
            if init_module_factory().is_ok() {
                match get_module_factory() {
                    Ok(factory_guard) => {
                        if let Some(factory) = factory_guard.as_ref() {
                            install_drawable_modules(factory);
                        } else {
                            warn!(
                                "ModuleFactory still not initialised after retry while creating draw modules"
                            );
                        }
                    }
                    Err(_) => warn!(
                        "Failed to lock ModuleFactory after retry while creating draw modules"
                    ),
                }
            } else {
                warn!("ModuleFactory initialisation failed while creating draw modules");
            }
        }

        if !drawable_modules.is_empty() {
            match drawable.write() {
                Ok(mut guard) => {
                    for (interface_mask, name, tag, module_data, module) in drawable_modules {
                        let _ = guard.add_module(interface_mask, name, tag, module_data, module);
                    }
                }
                Err(_) => warn!("Drawable lock poisoned while installing draw modules"),
            }
        }

        // Match C++ bindObjectAndDrawable ordering: draw modules are created
        // first, then receive their Object association and bound callback.
        let binding = {
            let owner = base_object.read().expect("drawable owner poisoned");
            crate::object::draw::draw_module::DrawModuleBindingContext::from_owner(&owner)
        };
        Drawable::bind_to_object_with_context(&drawable, base_object, &binding);

        // Associate drawable with object
        if let Ok(mut obj_guard) = base_object.write() {
            obj_guard.set_drawable(Some(Arc::clone(&drawable)));
        }

        Ok(())
    }

    fn update_pool_stats(&mut self, object_type: &ObjectType) {
        let stats = self.pool_stats.entry(*object_type).or_default();
        stats.allocated += 1;
        stats.in_use += 1;
        stats.peak_usage = stats.peak_usage.max(stats.in_use);
    }

    fn update_pool_stats_destroyed(&mut self, object_type: &ObjectType) {
        if let Some(stats) = self.pool_stats.get_mut(object_type) {
            stats.in_use = stats.in_use.saturating_sub(1);
        }
    }
}

/// Object type enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ObjectType {
    BaseObject,
    Unit,
    Structure,
    Projectile,
    SimpleObject,
}

impl std::fmt::Display for ObjectType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::BaseObject => "BaseObject",
            Self::Unit => "Unit",
            Self::Structure => "Structure",
            Self::Projectile => "Projectile",
            Self::SimpleObject => "SimpleObject",
        })
    }
}

/// Object factory statistics
#[derive(Debug, Clone)]
pub struct ObjectFactoryStats {
    pub total_objects: u32,
    pub total_created: u32,
    pub total_destroyed: u32,
    pub units: u32,
    pub structures: u32,
    pub projectiles: u32,
    pub simple_objects: u32,
    pub pool_stats: HashMap<String, PoolStats>,
}

/// The published world's object factory.
pub fn get_object_factory() -> Arc<RwLock<ObjectFactory>> {
    Arc::clone(&crate::system::engine_stores::active_services().logic_managers().object_factory)
}

/// C++ Drawable ctor: skip when Extra Animations is off and MinLODRequired is above static LOD.
fn draw_module_below_min_lod(data: &dyn ModuleData) -> bool {
    if !game_engine::common::global_data::read().use_draw_module_lod {
        return false;
    }
    let required = data.get_minimum_required_game_lod() as i32;
    let current = match game_engine::common::game_lod::get_static_lod()
        .to_ascii_uppercase()
        .as_str()
    {
        "LOW" => 0,
        "HIGH" => 2,
        _ => 1,
    };
    required > current
}

#[cfg(test)]
#[path = "object_factory_tests.rs"]
mod tests;
