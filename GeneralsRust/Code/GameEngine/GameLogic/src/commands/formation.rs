//! Formation System (minimal stub; `FormationManager` owned by `GameLogic`).

use std::sync::{Arc, RwLock};

use crate::common::{AsciiString, Coord3D, Int, ObjectID, Real, UnsignedInt};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FormationType {
    #[default]
    None,
    Line,
    Column,
    Box,
    Wedge,
    Circle,
    Custom(u32),
}

#[derive(Debug, Clone, Default)]
pub struct FormationSettings {
    pub formation_type: FormationType,
    pub unit_spacing: Real,
    pub orientation: Real,
    pub maintain_during_movement: bool,
    pub maintain_during_combat: bool,
    pub stiffness: Real,
    pub max_deviation: Real,
    pub reformation_speed: Real,
}

#[derive(Debug, Clone)]
pub struct FormationPosition {
    pub relative_position: Coord3D,
    pub priority: u32,
    pub facing_offset: Real,
    pub assigned_object: Option<ObjectID>,
    pub is_occupied: bool,
}

impl FormationPosition {
    pub fn new(relative_pos: Coord3D, priority: u32) -> Self {
        Self {
            relative_position: relative_pos,
            priority,
            facing_offset: 0.0,
            assigned_object: None,
            is_occupied: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FormationTemplate {
    pub name: AsciiString,
    pub formation_type: FormationType,
    pub positions: Vec<FormationPosition>,
    pub default_settings: FormationSettings,
    pub max_units: usize,
    pub min_units: usize,
}

impl FormationTemplate {
    fn empty(name: &str, formation_type: FormationType, max_units: usize, min_units: usize) -> Self {
        Self {
            name: AsciiString::from(name),
            formation_type,
            positions: Vec::new(),
            default_settings: FormationSettings { formation_type, ..Default::default() },
            max_units,
            min_units,
        }
    }
    pub fn create_line_formation(unit_count: usize, _spacing: Real) -> Self { Self::empty("Line", FormationType::Line, unit_count, 2) }
    pub fn create_column_formation(unit_count: usize, _spacing: Real) -> Self { Self::empty("Column", FormationType::Column, unit_count, 2) }
    pub fn create_box_formation(width: usize, height: usize, _spacing: Real) -> Self { Self::empty("Box", FormationType::Box, width * height, 4) }
    pub fn create_wedge_formation(unit_count: usize, _spacing: Real) -> Self { Self::empty("Wedge", FormationType::Wedge, unit_count, 3) }
    pub fn create_circle_formation(unit_count: usize, _radius: Real) -> Self { Self::empty("Circle", FormationType::Circle, unit_count, 3) }
    pub fn scale_for_unit_count(&self, _unit_count: usize) -> FormationTemplate { self.clone() }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormationState {
    Forming,
    Holding,
    Moving,
    Combat,
    Disbanding,
}

#[derive(Debug, Clone)]
pub struct Formation {
    pub id: UnsignedInt,
    pub template: FormationTemplate,
    pub settings: FormationSettings,
    pub objects: Vec<ObjectID>,
    pub center_position: Coord3D,
    pub orientation: Real,
    pub movement_target: Option<Coord3D>,
    pub state: FormationState,
    pub created_frame: UnsignedInt,
    pub last_update_frame: UnsignedInt,
    pub owner_player: Int,
}

impl Formation {
    pub fn new(id: UnsignedInt, template: FormationTemplate, objects: Vec<ObjectID>, owner: Int, frame: UnsignedInt) -> Self {
        Self {
            id,
            settings: template.default_settings.clone(),
            template,
            objects,
            center_position: Coord3D::new(0.0, 0.0, 0.0),
            orientation: 0.0,
            movement_target: None,
            state: FormationState::Forming,
            created_frame: frame,
            last_update_frame: frame,
            owner_player: owner,
        }
    }
    pub fn assign_positions(&mut self, _object_lookup: &dyn FormationObjectLookup) {}
    pub fn update_center(&mut self, _object_lookup: &dyn FormationObjectLookup) {}
    pub fn set_movement_target(&mut self, target: Coord3D) {
        self.movement_target = Some(target);
        self.state = FormationState::Moving;
    }
    pub fn has_reached_target(&self) -> bool { true }
    pub fn remove_object(&mut self, _object_id: ObjectID) -> bool { false }
    pub fn add_object(&mut self, _object_id: ObjectID) -> bool { false }
    pub fn is_viable(&self) -> bool { false }
}

#[derive(Debug, Clone)]
pub struct FormationMovementOrder {
    pub object_id: ObjectID,
    pub target_position: Coord3D,
    pub target_facing: Real,
    pub priority: u32,
    pub formation_speed: Real,
}

pub trait FormationObjectLookup: Send + Sync {
    fn get_object_position(&self, id: ObjectID) -> Option<Coord3D>;
    fn is_object_alive(&self, id: ObjectID) -> bool;
    fn get_object_speed(&self, id: ObjectID) -> Option<Real>;
    fn can_object_move(&self, id: ObjectID) -> bool;
}

#[derive(Default)]
pub struct FormationManager;

impl FormationManager {
    pub fn new() -> Self { Self }
    pub fn set_object_lookup(&mut self, _lookup: Arc<RwLock<dyn FormationObjectLookup>>) {}
    pub fn create_formation(&mut self, _template_name: &str, _objects: Vec<ObjectID>, _owner: Int) -> Option<UnsignedInt> { None }
    pub fn update(&mut self, _frame: UnsignedInt) {}
    pub fn get_formation_mut(&mut self, _formation_id: UnsignedInt) -> Option<&mut Formation> { None }
    pub fn register_template(&mut self, _name: AsciiString, _template: FormationTemplate) {}
    pub fn get_template_names(&self) -> Vec<&str> { Vec::new() }
}
