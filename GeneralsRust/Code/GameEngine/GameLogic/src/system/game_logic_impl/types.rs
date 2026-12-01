/// Wave 344: skip only when BOTH the dual-world registry and GameLogic are empty.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    if !crate::object::registry::OBJECT_REGISTRY.is_empty() {
        return false;
    }
    match crate::system::game_logic::get_game_logic().try_lock() {
        Ok(logic) => logic.all_objects.is_empty() && logic.objects.is_empty(),
        // Lock held = live GameLogic call; C++ has no registry skip.
        Err(_) => false,
    }
}

const DEFAULT_WORLD_WIDTH: Real = 64.0;
const DEFAULT_WORLD_HEIGHT: Real = 64.0;

#[derive(Debug, Clone, Default)]
pub struct Snapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildableStatus {
    Available,
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrcMode {
    Disabled,
    Cached,
    Recalc,
}

/// C++ `XferCRC` used by `GameLogic::getCRC`. Implements both Xfer stacks so

/// C++ `GameLogic::sendObjectCreated` — compatibility entry point by Object ID.
pub fn send_object_created(object_id: ObjectID) {
    let Some(world) = crate::system::engine_stores::try_active_services() else {
        return;
    };
    if let Some(object) = world.object_registry().get_object(object_id) {
        send_object_created_in(&world, &object);
    }
}

fn send_object_created_in(
    world: &Arc<crate::system::engine_stores::WorldServices>,
    object: &Arc<RwLock<Object>>,
) {
    let Ok(actor) = object.read() else {
        return;
    };
    if actor.get_drawable().is_some() {
        return;
    }
    let template = actor.get_template().clone();
    drop(actor);
    let draw_id = TheGameClient::create_drawable_in(world, template.as_ref());
    let Some(drawable) = TheGameClient::get_drawable_arc_in(world, draw_id) else {
        return;
    };
    attach_object_drawable(object, drawable);
}

/// C++ `GameLogic::sendObjectCreated(this)` from inside Object::initObject.
/// The factory holds the Object write lock throughout init, so this variant
/// uses the already-borrowed identity and installs the binding directly.
pub(crate) fn send_object_created_borrowed(object: &mut Object, object_arc: &Arc<RwLock<Object>>) {
    if object.get_drawable().is_some() {
        return;
    }
    let Some(world) = object
        .owning_world_services()
        .or_else(crate::system::engine_stores::try_active_services)
    else {
        return;
    };
    let draw_id = TheGameClient::create_drawable_in(&world, object.get_template().as_ref());
    let Some(drawable) = TheGameClient::get_drawable_arc_in(&world, draw_id) else {
        return;
    };
    let binding = crate::object::draw::draw_module::DrawModuleBindingContext::from_owner(object);
    crate::object::drawable::Drawable::bind_to_object_with_context(&drawable, object_arc, &binding);
    object.set_drawable(Some(drawable));
}

fn attach_object_drawable(
    object: &Arc<RwLock<Object>>,
    drawable: Arc<RwLock<crate::object::drawable::Drawable>>,
) {
    let binding = {
        let Ok(actor) = object.read() else {
            return;
        };
        crate::object::draw::draw_module::DrawModuleBindingContext::from_owner(&actor)
    };
    crate::object::drawable::Drawable::bind_to_object_with_context(&drawable, object, &binding);
    if let Ok(mut actor) = object.write() {
        actor.set_drawable(Some(drawable));
    }
}

/// C++ `GameLogic::bindObjectAndDrawable`.
pub fn bind_object_and_drawable(object_id: ObjectID, drawable_id: ObjectID) {
    let Some(client) = TheGameClient::get() else {
        return;
    };
    let Some(drawable) = client.get_drawable_arc(drawable_id) else {
        return;
    };
    let Some(object) = OBJECT_REGISTRY.get_object(object_id).or_else(|| {
        get_game_logic()
            .try_lock()
            .ok()
            .and_then(|logic| logic.find_object_by_id(object_id))
    }) else {
        return;
    };
    attach_object_drawable(&object, drawable);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameMode {
    Skirmish,
}

pub trait SubsystemInterface: Send + Sync {
    fn update(&mut self, _delta_time: f32) {}
}

pub const MAX_SLOTS: usize = 32;

#[derive(Debug, Default)]
pub struct PartitionManagerFactory;

#[derive(Debug, Default)]
pub struct TheObjectFactory;

impl TheObjectFactory {
    pub fn find_template(name: &str) -> Option<Arc<dyn crate::common::ThingTemplate>> {
        crate::helpers::TheThingFactory::find_template(name)
    }

    pub fn new_object(
        template: Arc<dyn crate::common::ThingTemplate>,
        team: Option<Arc<RwLock<Team>>>,
    ) -> Result<Arc<RwLock<Object>>, Box<dyn std::error::Error + Send + Sync>> {
        Self::new_object_with_status(template, team, crate::common::ObjectStatusMaskType::NONE)
    }

    /// C++ `ThingFactory::newObject` / `friend_createObject` — statusBits then onCreate.
    pub fn new_object_with_status(
        template: Arc<dyn crate::common::ThingTemplate>,
        team: Option<Arc<RwLock<Team>>>,
        status_bits: crate::common::ObjectStatusMaskType,
    ) -> Result<Arc<RwLock<Object>>, Box<dyn std::error::Error + Send + Sync>> {
        let object_id = {
            let mutex = get_game_logic();
            let mut logic = mutex
                .lock()
                .map_err(|_| "GameLogic mutex poisoned when allocating object id")?;
            logic.allocate_object_id()
        };

        let mut status_mask = template.get_initial_object_status();
        status_mask |= status_bits;
        let object = Object::new_with_id(template.clone(), object_id, status_mask, team)?;

        {
            let mutex = get_game_logic();
            let mut logic = mutex
                .lock()
                .map_err(|_| "GameLogic mutex poisoned when registering object")?;
            logic
                .admit_object(object.clone())
                .map_err(|err| format!("Failed to register object: {:?}", err))?;
        }

        // ThingFactory.cpp:303-319: onCreate, partition registration, initObject.
        object
            .write()
            .map_err(|e| format!("object write lock poisoned: {}", e))?
            .run_on_create();
        get_game_logic()
            .lock()
            .map_err(|_| "GameLogic mutex poisoned when registering object partition")?
            .register_object_with_partition(object_id, &object);
        object
            .write()
            .map_err(|e| format!("object write lock poisoned: {}", e))?
            .init_object_after_create();

        Ok(object)
    }
}

/// Fixed simulation frame rate (30 FPS for C&C Generals)
pub const DEFAULT_TICK_FPS: u32 = 30;
/// Fixed time step per frame in seconds
pub const FIXED_DELTA_TIME: f32 = 1.0 / 30.0;

/// C++ parity hook for `setFPMode()` from `FPUControl.h`.
///
/// The original game resets x87 control flags because DirectX could leave FP state dirty.
/// In Rust on modern targets we run with stable IEEE-754 defaults, so this is intentionally
/// a no-op placeholder and explicit call site for parity bookkeeping.
pub fn set_fp_mode() {}

// C++ GameLogic::update has no per-frame sleepy cap. MAX_SUO=256 is destroy
// bookkeeping only. Do not throttle due modules here.

/// Game mode constants (matching C++ enum values)
pub use generals_game_domain::primitives::{
    GAME_INTERNET, GAME_LAN, GAME_NONE, GAME_REPLAY, GAME_SHELL, GAME_SINGLE_PLAYER,
    GAME_SKIRMISH,
};

/// Error types for GameLogic operations
#[derive(Debug, Clone)]
pub enum GameLogicError {
    /// Object with specified ID was not found
    ObjectNotFound(ObjectID),
    /// Physics system error
    PhysicsError(String),
    /// Scripting system error
    ScriptError(String),
    /// AI system error
    AIError(String),
    /// Invalid state transition or operation
    InvalidState(String),
    /// Command processing error
    CommandError(String),
    /// Vision/shroud update error
    VisionError(String),
    /// Generic error with message
    Generic(String),
}

impl std::fmt::Display for GameLogicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GameLogicError::ObjectNotFound(id) => write!(f, "Object not found: {}", id),
            GameLogicError::PhysicsError(msg) => write!(f, "Physics error: {}", msg),
            GameLogicError::ScriptError(msg) => write!(f, "Script error: {}", msg),
            GameLogicError::AIError(msg) => write!(f, "AI error: {}", msg),
            GameLogicError::InvalidState(msg) => write!(f, "Invalid state: {}", msg),
            GameLogicError::CommandError(msg) => write!(f, "Command error: {}", msg),
            GameLogicError::VisionError(msg) => write!(f, "Vision error: {}", msg),
            GameLogicError::Generic(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for GameLogicError {}

/// Player configuration for game setup
#[derive(Debug, Clone)]
pub struct PlayerConfig {
    pub name: String,
    pub faction: String,
    pub color: Color,
    pub is_human: bool,
    pub team_id: Int,
}

/// Main GameLogic singleton - orchestrates all game systems
///
/// ## C++ Reference: GameLogic class (GameLogic.h lines 104-390)
///
/// This structure maintains the entire game state and coordinates updates
/// across all subsystems. It mirrors the C++ GameLogic singleton.
pub struct GameLogic {
    // World dimensions
    width: Real,
    height: Real,

    // Frame tracking
    frame: UnsignedInt,
    game_time: f32,
    is_in_update: Bool,

    // Random seed for deterministic replay/sync
    random_seed: u64,

    // CRC for lockstep synchronization (C++ GameLogic.h:272)
    crc_cache: UnsignedInt,
    crc_interval: UnsignedInt,

    // Object management
    next_object_id: ObjectID,
    all_objects: Vec<ObjectID>,
    dead_objects: Vec<ObjectID>,
    objects: HashMap<ObjectID, Arc<RwLock<Object>>>,
    /// Explicit Core owner used by synchronous Object destruction cleanup.
    /// Constructors stay inert; runtime owners install their EngineStores.
    pathfinding_owner: Option<Arc<crate::system::engine_stores::EngineStores>>,
    /// Main's service owner when there is no Core EngineStores owner.
    world_services: Option<std::sync::Weak<crate::system::engine_stores::WorldServices>>,
    /// C++ `TheCaveSystem` of this driving GameLogic. The trackers are part
    /// of this value; callbacks receive a borrow instead of selecting a world.
    cave_system: crate::system::cave_system::CaveSystem,

    // Player/Team management (references only)
    // Actual player list is managed by player_list() singleton

    // Subsystems
    /// C++ `ThePartitionManager` (shared with `WorldLogicManagers::partition`).
    partition: Arc<RwLock<PartitionManager>>,
    physics_world: PhysicsWorld,

    // Event/Command queues
    event_queue: Vec<GameEvent>,
    command_queue: VecDeque<GameCommand>,
    /// Active formations for this world. One manager per GameLogic so
    /// concurrent games do not share formation membership or ids.
    formation_manager: crate::commands::FormationManager,
    radar_updates: Vec<RadarUpdate>,
    objects_changed_trigger_areas: VecDeque<ObjectID>,
    frame_objects_changed_trigger_areas: UnsignedInt,

    // Game state
    game_mode: Int,
    campaign_session_requires_recipient: bool,
    campaign_session_is_challenge: bool,
    saved_skirmish_info: Option<game_engine::System::ChallengeGameInfoXfer>,
    game_paused: Bool,
    loading_map: Bool,
    loading_save: Bool,
    is_scoring_enabled: Bool,
    show_behind_building_markers: Bool,
    draw_icon_ui: Bool,
    show_dynamic_lod: Bool,
    /// Rank cap for a standalone logic without an EngineStores owner.
    standalone_rank_level_limit: Int,
    buildable_status_overrides: HashMap<String, Int>,
    superweapon_restriction: UnsignedShort,

    // Update module tracking (sleepy vs normal updates)
    sleepy_updates: SleepyUpdateQueue,
    normal_updates: Vec<NormalUpdateEntry>,
    // Registration order only; heap/normal entries own each shared module once.
    module_lookup: HashMap<ObjectID, Vec<ModuleIdentity>>,
    global_weapon_bonus_set: WeaponBonusSet,

    // Control bar button overrides (C++ GameLogic.h line 266: ControlBarOverrideMap)
    pub(crate) control_bar_overrides: crate::control_bar::ControlBarOverrides,

    // C++ parity: m_objectTOC — compact thing-template name→id map for save/load
    object_toc: Vec<ObjectTOCEntry>,

    /// Honesty: last `update()` returned without running a C++-parity tick
    /// (empty dual-world registry AND empty `objects`). Host may still treat
    /// `Ok(())` as "frame accepted"; this flag says it was an empty no-op.
    pub last_update_was_empty_noop: bool,
    /// Count of empty-world no-op ticks. Not a C++ `m_frame` increment.
    pub empty_world_tick: UnsignedInt,
}

impl GameLogic {
    /// True when the last `update()` skipped C++ phase order (empty world).
    #[inline]
    pub fn last_update_was_empty_noop(&self) -> bool {
        self.last_update_was_empty_noop
    }

    /// How many empty-world no-op ticks have been accepted. Not `m_frame`.
    #[inline]
    pub fn empty_world_tick_count(&self) -> UnsignedInt {
        self.empty_world_tick
    }
}

#[derive(Debug, Clone)]
pub struct ObjectTOCEntry {
    pub name: String,
    pub id: UnsignedShort,
}

/// Entry for sleepy update queue (priority queue by wake frame)
#[derive(Clone)]
pub struct SleepyUpdateEntry {
    wake_frame: UnsignedInt,
    phase: SleepyUpdatePhase,
    object_id: ObjectID,
    module: UpdateModulePtr,
}

/// Entry for normal (every-frame) update queue
#[derive(Clone)]
struct NormalUpdateEntry {
    object_id: ObjectID,
    phase: SleepyUpdatePhase,
    module: UpdateModulePtr,
}

impl Default for GameLogic {
    fn default() -> Self {
        Self::with_partition(Arc::new(RwLock::new(PartitionManager::new())))
    }
}

impl GameLogic {
    fn with_partition(partition: Arc<RwLock<PartitionManager>>) -> Self {
        Self {
            width: 0.0,
            height: 0.0,
            frame: 0,
            game_time: 0.0,
            is_in_update: false,
            random_seed: 0,
            crc_cache: 0,
            crc_interval: game_engine::common::crc_debug::replay_crc_interval() as UnsignedInt,
            next_object_id: 1,
            all_objects: Vec::new(),
            dead_objects: Vec::new(),
            objects: HashMap::new(),
            pathfinding_owner: None,
            world_services: None,
            cave_system: crate::system::cave_system::CaveSystem::new(),
            partition,
            physics_world: PhysicsWorld::new(),
            event_queue: Vec::new(),
            command_queue: VecDeque::new(),
            formation_manager: crate::commands::FormationManager::new(),
            radar_updates: Vec::new(),
            objects_changed_trigger_areas: VecDeque::new(),
            frame_objects_changed_trigger_areas: 0,

            game_mode: GAME_NONE,
            campaign_session_requires_recipient: false,
            campaign_session_is_challenge: false,
            saved_skirmish_info: None,
            game_paused: false,
            loading_map: false,
            loading_save: false,
            is_scoring_enabled: true,
            show_behind_building_markers: true,
            draw_icon_ui: true,
            show_dynamic_lod: true,
            standalone_rank_level_limit: crate::player::DEFAULT_RANK_LEVEL_LIMIT,
            buildable_status_overrides: HashMap::new(),
            superweapon_restriction: 0,
            sleepy_updates: SleepyUpdateQueue::default(),
            normal_updates: Vec::new(),
            module_lookup: HashMap::new(),
            global_weapon_bonus_set: WeaponBonusSet::new(),
            control_bar_overrides: Default::default(),
            object_toc: Vec::new(),
            last_update_was_empty_noop: false,
            empty_world_tick: 0,
        }
    }
}
