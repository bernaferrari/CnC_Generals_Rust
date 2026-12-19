//! Movement Coordinator
//!
//! Coordinates movement of units in formation, handles speed matching,
//! and integrates with pathfinding systems.

use super::formation_calculator::FormationLayout;
use super::formation_types::{FormationSettings, FormationShape};
use super::{FormationError, FormationResult};
use crate::common::{Coord3D, ObjectID, Real};
use std::collections::HashMap;

/// Movement order for a single unit
#[derive(Debug, Clone)]
pub struct MovementOrder {
    /// Unit to move
    pub unit_id: ObjectID,

    /// Target position
    pub target_position: Coord3D,

    /// Target facing direction
    pub target_facing: Real,

    /// Movement speed
    pub speed: Real,

    /// Priority (0 = highest)
    pub priority: u32,

    /// Is this a formation-keeping move
    pub formation_move: bool,
}

/// Speed matching strategy
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedMatchStrategy {
    /// Match slowest unit
    Slowest,
    /// Match average speed
    Average,
    /// Match leader speed
    Leader,
    /// Weighted average by unit importance
    Weighted,
}

/// Speed matcher for formation movement
pub struct SpeedMatcher {
    /// Unit speeds
    unit_speeds: HashMap<ObjectID, Real>,

    /// Speed matching strategy
    strategy: SpeedMatchStrategy,

    /// Cached formation speed
    formation_speed: Option<Real>,

    /// Speed needs recalculation
    dirty: bool,
}

impl SpeedMatcher {
    /// Create new speed matcher
    pub fn new(strategy: SpeedMatchStrategy) -> Self {
        Self {
            unit_speeds: HashMap::new(),
            strategy,
            formation_speed: None,
            dirty: true,
        }
    }

    /// Set unit speed
    pub fn set_unit_speed(&mut self, unit_id: ObjectID, speed: Real) {
        self.unit_speeds.insert(unit_id, speed);
        self.dirty = true;
    }

    /// Remove unit
    pub fn remove_unit(&mut self, unit_id: ObjectID) {
        self.unit_speeds.remove(&unit_id);
        self.dirty = true;
    }
}

/// Formation pathfinder - calculates paths for formation movement
pub struct FormationPathfinder {
    /// Current formation layout
    layout: Option<FormationLayout>,

    /// Path waypoints for formation center
    center_path: Vec<Coord3D>,

    /// Current waypoint index
    current_waypoint: usize,

    /// Path following threshold
    waypoint_threshold: Real,
}

impl FormationPathfinder {
    /// Create new formation pathfinder
    pub fn new() -> Self {
        Self {
            layout: None,
            center_path: Vec::new(),
            current_waypoint: 0,
            waypoint_threshold: 50.0,
        }
    }

    /// Set formation layout
    pub fn set_layout(&mut self, layout: FormationLayout) {
        self.layout = Some(layout);
    }

    /// Set path for formation center
    pub fn set_path(&mut self, path: Vec<Coord3D>) {
        self.center_path = path;
        self.current_waypoint = 0;
    }

    /// Clear pathfinding data
    pub fn clear(&mut self) {
        self.center_path.clear();
        self.current_waypoint = 0;
    }
}

impl Default for FormationPathfinder {
    fn default() -> Self {
        Self::new()
    }
}

/// Movement coordinator - coordinates all formation movement
pub struct MovementCoordinator {
    /// Speed matcher
    speed_matcher: SpeedMatcher,

    /// Formation pathfinder
    pathfinder: FormationPathfinder,

    /// Formation settings
    settings: FormationSettings,

    /// Current movement orders
    current_orders: Vec<MovementOrder>,

    /// Leader unit ID
    leader_id: Option<ObjectID>,

    /// Is formation currently moving
    is_moving: bool,
}

impl MovementCoordinator {
    /// Create new movement coordinator
    pub fn new(settings: FormationSettings) -> Self {
        Self {
            speed_matcher: SpeedMatcher::new(SpeedMatchStrategy::Slowest),
            pathfinder: FormationPathfinder::new(),
            settings,
            current_orders: Vec::new(),
            leader_id: None,
            is_moving: false,
        }
    }

    /// Set formation layout
    pub fn set_layout(&mut self, layout: FormationLayout) {
        self.pathfinder.set_layout(layout);
    }

    /// Set path for formation
    pub fn set_path(&mut self, path: Vec<Coord3D>) {
        let is_empty = path.is_empty();
        self.pathfinder.set_path(path);
        self.is_moving = !is_empty;
    }

    /// Add unit with speed
    pub fn add_unit(&mut self, unit_id: ObjectID, speed: Real) {
        self.speed_matcher.set_unit_speed(unit_id, speed);
    }

    /// Remove unit
    pub fn remove_unit(&mut self, unit_id: ObjectID) {
        self.speed_matcher.remove_unit(unit_id);
    }

    /// Stop movement
    pub fn stop(&mut self) {
        self.is_moving = false;
        self.pathfinder.clear();
        self.current_orders.clear();
    }
}
