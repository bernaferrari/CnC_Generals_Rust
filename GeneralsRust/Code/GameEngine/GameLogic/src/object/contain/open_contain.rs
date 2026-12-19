//! Open Contain Module
//!
//! The base OpenContainer ContainModule allows objects to be contained inside of other
//! objects. This provides the fundamental containment functionality that is common to
//! all container modules.

use generals_sim::containment_door::OpenContainDoor;
use generals_sim::containment_exit::ExitPathCursor;
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock, Weak};

use crate::common::audio::AudioEventRts;
use crate::common::{
    Coord3D, GameResult, KindOf, MODELCONDITION_DOOR_1_CLOSING, MODELCONDITION_DOOR_1_OPENING,
    ModelConditionFlags, ObjectID, PlayerMaskType, UnsignedInt,
};
use crate::damage::DamageInfo;
use crate::modules::{ContainModuleInterface, ContainWant, UpdateSleepTime};
use crate::object::Object;
use crate::object::drawable::DrawableArcExt;
use game_engine::common::thing::module::{ModuleDataHandle, ModuleDataView};

#[path = "open_admission.rs"]
mod admission;
mod containment;
mod exit;
mod firepoints;
mod lifecycle;
mod module_data;
#[path = "open_owned_enter.rs"]
pub(in crate::object::contain) mod owned_enter;
#[path = "open_owned_remove.rs"]
pub(in crate::object::contain) mod owned_remove;
mod traits;

pub(super) use module_data::OPEN_CONTAIN_FIELDS;
use module_data::leftover_contain_sound_name_is_playable;
pub use module_data::{
    OpenContainModuleData, leftover_contain_module_enter_sound, leftover_contain_module_exit_sound,
    leftover_do_load_sound, leftover_do_unload_sound,
};

type ObjectId = ObjectID;
type FirePointMatrix = [[f32; 4]; 3];

/// Constant for unlimited contain capacity
pub const CONTAIN_MAX_UNKNOWN: i32 = -1;
const MAX_FIRE_POINTS: usize = 32;

/// Open contain module - base functionality for all containers
#[derive(Debug)]
pub struct OpenContain {
    /// Owning object id (resolve for the duration of an op)
    object_id: ObjectID,
    /// Receiving world (C++ the GameEngine owning this Object).
    world: Option<Weak<crate::system::engine_stores::WorldServices>>,
    /// UpdateModule base scheduler state.
    next_call_frame_and_phase: UnsignedInt,
    /// Contained object IDs (stable; resolve for the duration of an op).
    contained_object_ids: Vec<ObjectID>,
    /// Track objects requesting enter/exit to support container-specific gating.
    /// BTreeMap so xfer/CRC walk ObjectID order, matching C++ `std::map`.
    object_enter_exit_info: BTreeMap<ObjectID, ContainWant>,
    /// Contained IDs read from a save stream and resolved after all objects load.
    xfer_contain_id_list: Vec<ObjectID>,
    /// Player mask for the last player that entered this container.
    player_who_entered: PlayerMaskType,
    /// Last frame a load sound played.
    last_load_sound_frame: UnsignedInt,
    /// Last frame an unload sound played.
    last_unload_sound_frame: UnsignedInt,
    /// Whether load sounds are enabled.
    load_sounds_enabled: bool,
    /// Frames remaining before door closes (0 when idle).
    containment_door: OpenContainDoor,
    /// Number of stealth garrison units in this container.
    stealth_units_contained: UnsignedInt,
    /// Exit path suffix to use next when multiple paths are available.
    exit_path_cursor: ExitPathCursor,
    /// Cached drawable condition state used to redeploy firepoint occupants.
    condition_state: ModelConditionFlags,
    /// Cached FIREPOINT transforms; C++ Matrix3D serializes 3 rows of 4 floats.
    fire_points: [FirePointMatrix; MAX_FIRE_POINTS],
    fire_point_start: i32,
    fire_point_next: i32,
    fire_point_size: i32,
    no_fire_points_in_art: bool,
    rally_point: Coord3D,
    rally_point_exists: bool,
    /// Module configuration data
    module_data: ModuleDataView<OpenContainModuleData>,
    passengers_allowed_to_fire: bool,
}

impl OpenContain {
    /// Bind the receiving world (see [`crate::object::ObjectWorld`]).
    pub fn bind_owning_world(&mut self, world: &Weak<crate::system::engine_stores::WorldServices>) {
        self.world = Some(world.clone());
    }

    /// Receiving world, when bound and still alive.
    pub(crate) fn owning_world(&self) -> Option<Arc<crate::system::engine_stores::WorldServices>> {
        self.world.as_ref().and_then(Weak::upgrade)
    }

    /// Object lookups for this container: the bound world's registry only.
    /// An unbound container (no world assembled it) resolves nothing.
    pub(crate) fn objects(&self) -> crate::object::registry::ObjectLookup {
        crate::object::registry::ObjectLookup::World(
            self.owning_world()
                .map(|services| Arc::clone(services.object_registry())),
        )
    }

    /// C++ `ThePlayerList` of the owning world; `None` when unbound.
    pub(crate) fn players(&self) -> Option<Arc<RwLock<crate::player::PlayerList>>> {
        self.owning_world().map(|world| Arc::clone(world.players()))
    }

    /// C++ `TheTeamFactory->findTeamByID` on the owning world's factory.
    pub(crate) fn find_world_team(
        &self,
        team_id: crate::team::TeamID,
    ) -> Option<Arc<RwLock<crate::team::Team>>> {
        self.owning_world()?
            .team_factory()
            .lock()
            .ok()?
            .instances()
            .find_by_id(team_id)
    }

    /// C++ `TheGlobalData->m_maxTunnelCapacity` of the owning world
    /// (TunnelTracker::getContainMax, TunnelTracker.cpp:81-84). GameData's
    /// default is 0, which admits nobody.
    pub(crate) fn world_tunnel_capacity(&self) -> i32 {
        self.owning_world()
            .and_then(|world| world.common().system.global_data.lock().ok()?.clone())
            .map_or(0, |data| data.read().max_tunnel_capacity)
    }

    /// C++ `TheGlobalData->m_timeOfDay` of the owning world.
    pub(crate) fn time_of_day(&self) -> crate::common::audio::TimeOfDay {
        self.owning_world()
            .and_then(|world| world.common().system.global_data.lock().ok()?.clone())
            .map(|data| crate::helpers::map_time_of_day(data.read().time_of_day))
            .unwrap_or(crate::common::audio::TimeOfDay::Day)
    }

    /// C++ `TheGameLogic->getFrame()` of the owning world.
    pub(crate) fn logic_frame(&self) -> UnsignedInt {
        self.owning_world().map_or(0, |world| world.logic_frame())
    }

    /// C++ `TheGameLogic->destroyObject` on the owning world.
    pub(crate) fn destroy_world_object(
        &self,
        object_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.owning_world()
            .ok_or("OpenContain has no live owning world")?
            .destroy_logic_object(object_id)
    }

    /// Create a new OpenContain module
    pub fn new(object: Weak<RwLock<Object>>, module_data: ModuleDataHandle) -> GameResult<Self> {
        let object_id = object
            .upgrade()
            .and_then(|arc| arc.read().ok().map(|g| g.get_id()))
            .unwrap_or(crate::common::INVALID_ID);
        Self::new_for_owner(object_id, module_data)
    }

    /// Authored installation already knows the driving Object's identity.
    /// Construction only initializes owned module state; it does not resolve
    /// an active world or publish this container.
    pub(crate) fn new_for_owner(
        object_id: ObjectID,
        module_data: ModuleDataHandle,
    ) -> GameResult<Self> {
        let module_data = crate::contain_module_overrides::open_contain_data_view(module_data);
        Self::new_for_owner_with_data_view(object_id, module_data)
    }

    pub(crate) fn new_with_data_view(
        object: Weak<RwLock<Object>>,
        module_data: ModuleDataView<OpenContainModuleData>,
    ) -> GameResult<Self> {
        let object_id = object
            .upgrade()
            .and_then(|arc| arc.read().ok().map(|g| g.get_id()))
            .unwrap_or(crate::common::INVALID_ID);
        Self::new_for_owner_with_data_view(object_id, module_data)
    }

    pub(crate) fn new_for_owner_with_data_view(
        object_id: ObjectID,
        module_data: ModuleDataView<OpenContainModuleData>,
    ) -> GameResult<Self> {
        let passengers_allowed_to_fire = module_data.read().passengers_allowed_to_fire;
        Ok(Self {
            world: None,
            object_id,
            next_call_frame_and_phase: 0,
            contained_object_ids: Vec::new(),
            object_enter_exit_info: BTreeMap::new(),
            xfer_contain_id_list: Vec::new(),
            player_who_entered: PlayerMaskType::none(),
            last_load_sound_frame: 0,
            last_unload_sound_frame: 0,
            load_sounds_enabled: true,
            containment_door: OpenContainDoor::default(),
            stealth_units_contained: 0,
            exit_path_cursor: ExitPathCursor::from_saved(1),
            condition_state: ModelConditionFlags::empty(),
            fire_points: [Self::identity_fire_point_matrix(); MAX_FIRE_POINTS],
            fire_point_start: -1,
            fire_point_next: 0,
            fire_point_size: 0,
            no_fire_points_in_art: false,
            rally_point: Coord3D::new(0.0, 0.0, 0.0),
            rally_point_exists: false,
            module_data,
            passengers_allowed_to_fire,
        })
    }

    const fn identity_fire_point_matrix() -> FirePointMatrix {
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ]
    }

    pub(crate) fn is_die_applicable(&self, obj: &Object, damage_info: &DamageInfo) -> bool {
        self.module_data
            .read()
            .die_mux_data
            .is_die_applicable(obj, damage_info)
    }

    /// Get the object this module belongs to
    pub fn get_object(&self) -> Option<Arc<RwLock<Object>>> {
        if self.object_id == crate::common::INVALID_ID {
            return None;
        }
        self.objects().get_object(self.object_id)
    }

    pub fn get_object_id(&self) -> ObjectID {
        self.object_id
    }

    fn with_object<R>(&self, f: impl FnOnce(&Object) -> R) -> Option<R> {
        if self.object_id == crate::common::INVALID_ID {
            return None;
        }
        self.objects().with_object(self.object_id, f)
    }

    fn set_door_condition(&self, opening: bool) {
        let owner_id = self.get_object_id();
        if owner_id == crate::common::INVALID_ID {
            return;
        }
        let (clear, set) = if opening {
            (MODELCONDITION_DOOR_1_CLOSING, MODELCONDITION_DOOR_1_OPENING)
        } else {
            (MODELCONDITION_DOOR_1_OPENING, MODELCONDITION_DOOR_1_CLOSING)
        };
        let _ = self.objects().with_object_mut(owner_id, |owner_guard| {
            let _ = owner_guard.clear_and_set_model_condition_flags(clear, set);
        });
    }

    /// Update method called once per frame
    pub fn update(&mut self) -> GameResult<UpdateSleepTime> {
        self.player_who_entered = PlayerMaskType::none();
        if let Err(err) = self.monitor_condition_changes() {
            log::warn!(
                "OpenContain::update monitorConditionChanges failed: {}",
                err
            );
        }
        if self.containment_door.tick().is_some() {
            self.set_door_condition(false);
        }
        if !self.object_enter_exit_info.is_empty() {
            self.prune_dead_wanters();
        }
        Ok(UpdateSleepTime::None)
    }

    /// Check art condition changes and redeploy occupants when FIREPOINT bones may have changed.
    pub fn monitor_condition_changes(&mut self) -> GameResult<()> {
        let owner_id = self.get_object_id();
        if owner_id == crate::common::INVALID_ID {
            return Ok(());
        }
        let Some(curr_condition) = self
            .objects()
            .with_object(owner_id, |owner_guard| {
                owner_guard
                    .get_drawable()
                    .map(|drawable| drawable.get_model_condition_flags())
            })
            .flatten()
        else {
            return Ok(());
        };
        if curr_condition != self.condition_state {
            if let Err(err) = self.redeploy_occupants() {
                log::warn!(
                    "OpenContain::monitorConditionChanges redeploy failed: {}",
                    err
                );
                return Ok(());
            }
            self.condition_state = curr_condition;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectRelationship {
    Ally,
    Enemy,
    Neutral,
    Self_,
}

#[derive(Debug, Clone)]
pub struct ObjectTemplate {
    // Implementation would be defined elsewhere
}

#[cfg(test)]
#[path = "owner_exit_goal_tests.rs"]
mod owner_exit_goal_tests;

#[cfg(test)]
#[path = "open_admission_tests.rs"]
mod open_admission_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "open_contain/overlord_admission_owner_tests.rs"]
mod overlord_admission_owner_tests;
