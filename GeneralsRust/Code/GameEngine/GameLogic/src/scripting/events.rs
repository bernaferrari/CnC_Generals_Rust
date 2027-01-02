//! Script Events System
//!
//! This module manages game events that can trigger scripts and conditions.

use super::{ScriptPriority, ScriptValue};
use crate::{GameLogicError, GameLogicResult};

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, RwLock};
use game_engine::common::clock::Instant;

/// Game event types
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub(crate) enum GameEventType {
    // Unit events
    UnitCreated,
    UnitDestroyed,
    UnitDamaged,
    UnitMoved,
    UnitAttacked,
    UnitUpgraded,
    UnitPromoted,
    UnitEntersArea,
    UnitLeavesArea,
    UnitIdle,
    UnitGarrisoned,
    UnitEvacuated,

    // Building events
    BuildingConstructed,
    BuildingDestroyed,
    BuildingDamaged,
    BuildingCaptured,
    BuildingUpgraded,
    BuildingPowerChanged,

    // Player events
    PlayerDefeated,
    PlayerVictorious,
    PlayerResourceChanged,
    PlayerTechnologyResearched,
    PlayerUpgradeGranted,
    PlayerAllianceChanged,

    // Combat events
    CombatStarted,
    CombatEnded,
    WeaponFired,
    DamageDealt,
    CriticalHit,
    UnitKilled,

    // Special power events
    SpecialPowerActivated,
    SpecialPowerReady,
    SpecialPowerOnCooldown,

    // Map events
    AreaRevealed,
    AreaShrouded,
    WeatherChanged,
    TimeOfDayChanged,

    // Game state events
    GameStarted,
    GamePaused,
    GameResumed,
    GameEnded,
    VictoryConditionMet,
    ObjectiveCompleted,
    ObjectiveFailed,

    // Script events
    ScriptExecuted,
    ScriptFailed,
    VariableChanged,
    TimerExpired,

    // Custom events
    Custom(String),
}

/// Game event data
#[derive(Debug, Clone)]
pub(crate) struct GameEvent {
    /// Event type
    pub(crate) event_type: GameEventType,
    /// Event parameters
    pub(crate) parameters: HashMap<String, ScriptValue>,
    /// Timestamp when event occurred
    pub(crate) timestamp: Instant,
    /// Event priority
    pub(crate) priority: ScriptPriority,
    /// Source object (if applicable)
    pub(crate) source_object: Option<u32>,
    /// Target object (if applicable)
    pub(crate) target_object: Option<u32>,
    /// Player involved (if applicable)
    pub(crate) player_id: Option<u32>,
    /// Event description
    pub(crate) description: String,
}

/// Event subscriber trait
pub(crate) trait EventSubscriber: Send + Sync {
}

/// Mutable state protected by [`EventManager`]'s single lock.
#[derive(Default)]
struct EventManagerState {
    /// Event subscribers
    subscribers: Vec<Arc<dyn EventSubscriber>>,
    /// Count of retained event history entries (capped at `max_history_size`)
    event_history_count: usize,
    /// Event statistics
    statistics: EventStatistics,
}

/// Game event manager
pub(crate) struct EventManager {
    /// Event queue
    event_queue: Arc<Mutex<VecDeque<GameEvent>>>,
    /// Subscribers, history, and statistics guarded by a single lock
    state: Arc<RwLock<EventManagerState>>,
    /// Maximum history size
    max_history_size: usize,
}

/// Event processing statistics
#[derive(Debug, Clone, Default)]
pub(crate) struct EventStatistics {
    /// Total events processed
    pub(crate) total_events: u64,
    /// Events processed by type
    pub(crate) events_by_type: HashMap<GameEventType, u64>,
    /// Average processing time per event
    pub(crate) avg_processing_time_ms: f64,
    /// Events in queue
    pub(crate) queued_events: u32,
    /// Active subscribers
    pub(crate) active_subscribers: u32,
    /// Failed events
    pub(crate) failed_events: u64,
}

impl GameEvent {
}

impl EventManager {
    /// Create a new event manager
    pub(crate) fn new() -> Self {
        Self {
            event_queue: Arc::new(Mutex::new(VecDeque::new())),
            state: Arc::new(RwLock::new(EventManagerState::default())),
            max_history_size: 10000,
        }
    }
}

impl Default for EventManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Named object tracker for script system
pub struct NamedObjectTracker {
    /// Name/ID maps and existence history guarded by a single lock
    state: Arc<RwLock<NamedObjectTrackerState>>,
}

/// Owned mutable state of [`NamedObjectTracker`] used only by a whole-world
/// transaction boundary.  Keeping the singleton's `Arc` wrapper in place is
/// important: existing systems retain that wrapper, so swapping the wrapper
/// itself would leave stale aliases in the active world.
#[derive(Default)]
pub(crate) struct NamedObjectTrackerState {
    name_to_id: HashMap<String, u32>,
    id_to_name: HashMap<u32, String>,
    name_history: HashSet<String>,
}

fn register_name_maps(
    names: &mut HashMap<String, u32>,
    ids: &mut HashMap<u32, String>,
    name: String,
    object_id: u32,
) {
    if let Some(old_name) = ids.insert(object_id, name.clone()) {
        names.remove(&old_name);
    }
    names.insert(name, object_id);
}

fn unregister_name_maps(
    names: &mut HashMap<String, u32>,
    ids: &mut HashMap<u32, String>,
    object_id: u32,
) -> Option<String> {
    let name = ids.remove(&object_id)?;
    names.remove(&name);
    Some(name)
}

impl NamedObjectTrackerState {
    pub(crate) fn register(&mut self, name: String, object_id: u32) {
        register_name_maps(
            &mut self.name_to_id,
            &mut self.id_to_name,
            name.clone(),
            object_id,
        );
        self.name_history.insert(name);
    }
    pub(crate) fn find(&self, name: &str) -> Option<u32> {
        self.name_to_id.get(name).copied()
    }
    pub(crate) fn name(&self, object_id: u32) -> Option<&str> {
        self.id_to_name.get(&object_id).map(String::as_str)
    }
}

impl NamedObjectTracker {
    /// Create a new named object tracker
    pub(crate) fn new() -> Self {
        Self {
            state: Arc::new(RwLock::new(NamedObjectTrackerState::default())),
        }
    }

    /// Register a named object
    pub(crate) fn register_named_object(&self, name: String, object_id: u32) -> GameLogicResult<()> {
        let mut state = self.state.write().map_err(|e| {
            GameLogicError::Threading(format!(
                "Failed to acquire named object tracker lock: {}",
                e
            ))
        })?;

        state.register(name.clone(), object_id);
        log::debug!("Registered named object: {} -> {}", name, object_id);

        Ok(())
    }

    /// Unregister an object
    pub(crate) fn unregister_object(&self, object_id: u32) -> GameLogicResult<()> {
        let mut state = self.state.write().map_err(|e| {
            GameLogicError::Threading(format!(
                "Failed to acquire named object tracker lock: {}",
                e
            ))
        })?;
        let state = &mut *state;
        if let Some(name) =
            unregister_name_maps(&mut state.name_to_id, &mut state.id_to_name, object_id)
        {
            log::debug!("Unregistered named object: {} (ID: {})", name, object_id);
        }
        Ok(())
    }

    /// Get object ID by name
    pub fn get_object_id(&self, name: &str) -> GameLogicResult<Option<u32>> {
        let state = self.state.read().map_err(|e| {
            GameLogicError::Threading(format!(
                "Failed to acquire named object tracker lock: {}",
                e
            ))
        })?;

        Ok(state.find(name))
    }

    /// Get object name by ID
    pub(crate) fn get_object_name(&self, object_id: u32) -> GameLogicResult<Option<String>> {
        let state = self.state.read().map_err(|e| {
            GameLogicError::Threading(format!(
                "Failed to acquire named object tracker lock: {}",
                e
            ))
        })?;

        Ok(state.name(object_id).map(str::to_owned))
    }
}

/// Area definition for trigger regions
#[derive(Debug, Clone)]
pub(crate) struct TriggerArea {
    /// Area name
    pub(crate) name: String,
    /// Center position
    pub(crate) center: [f32; 3],
    /// Radius for circular areas
    pub(crate) radius: Option<f32>,
    /// Rectangular bounds (min_x, min_y, max_x, max_y)
    pub(crate) bounds: Option<[f32; 4]>,
    /// Is area active
    pub(crate) active: bool,
    /// Player filter (None = all players)
    pub(crate) player_filter: Option<u32>,
    /// Polygon trigger name for terrain-backed areas
    pub(crate) polygon_name: Option<String>,
}

impl TriggerArea {
}

/// Mutable state protected by [`AreaTracker`]'s single lock.
#[derive(Default)]
struct AreaTrackerState {
    /// Registered trigger areas
    areas: HashMap<String, TriggerArea>,
    /// Objects in each area (area_name -> set of object IDs)
    objects_in_areas: HashMap<String, HashSet<u32>>,
    /// Last frame when an object entered an area (C++ Object::didEnter equivalent support)
    last_enter_frame: HashMap<(String, u32), u32>,
    /// Last frame when an object exited an area (C++ Object::didExit equivalent support)
    last_exit_frame: HashMap<(String, u32), u32>,
}

/// Area tracker for enter/exit events
pub(crate) struct AreaTracker {
    /// Areas, occupancy sets, and enter/exit frames guarded by a single lock
    state: Arc<RwLock<AreaTrackerState>>,
}

impl AreaTracker {
    /// Create a new area tracker
    pub(crate) fn new() -> Self {
        Self {
            state: Arc::new(RwLock::new(AreaTrackerState::default())),
        }
    }
}

impl Default for NamedObjectTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl Default for AreaTracker {
    fn default() -> Self {
        Self::new()
    }
}
