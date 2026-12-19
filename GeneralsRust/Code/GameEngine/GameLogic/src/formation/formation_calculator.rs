//! Formation Calculator
//!
//! Calculates formation positions, layouts, and transformations.

use super::formation_types::{FormationShape, FormationSlot, FormationType, ScatterPattern};
use super::{DEFAULT_SPACING, FormationError, FormationResult};
use crate::common::{Coord3D, ObjectID, Real};
use std::collections::HashMap;

/// Formation layout with world positions
#[derive(Debug, Clone)]
pub struct FormationLayout {
    /// Formation center in world coordinates
    pub center: Coord3D,

    /// Formation heading (radians)
    pub heading: Real,

    /// Assigned positions for each unit
    pub positions: HashMap<ObjectID, Coord3D>,

    /// Formation shape
    pub shape: FormationShape,
}

/// Position calculator for formations
pub struct PositionCalculator {
    /// Current formation shape
    shape: FormationShape,

    /// World center position
    center: Coord3D,

    /// Formation heading
    heading: Real,
}

impl PositionCalculator {
    /// Create new position calculator
    pub fn new(shape: FormationShape, center: Coord3D, heading: Real) -> Self {
        Self {
            shape,
            center,
            heading,
        }
    }

    /// Calculate world position for a slot
    pub fn calculate_world_position(&self, slot: &FormationSlot) -> Coord3D {
        let (sin_heading, cos_heading) = self.heading.sin_cos();
        Self::transform_to_world_with_trig(
            &self.center,
            cos_heading,
            sin_heading,
            &slot.relative_position,
        )
    }

    /// Transform relative position to world coordinates using precomputed trig.
    #[inline]
    fn transform_to_world_with_trig(
        center: &Coord3D,
        cos_heading: Real,
        sin_heading: Real,
        relative_pos: &Coord3D,
    ) -> Coord3D {
        let rotated_x = relative_pos.x * cos_heading - relative_pos.y * sin_heading;
        let rotated_y = relative_pos.x * sin_heading + relative_pos.y * cos_heading;
        Coord3D::new(
            center.x + rotated_x,
            center.y + rotated_y,
            center.z + relative_pos.z,
        )
    }

    /// Calculate optimal slot assignment for units
    pub fn assign_slots_optimal(
        &self,
        unit_positions: &HashMap<ObjectID, Coord3D>,
    ) -> HashMap<ObjectID, usize> {
        let (sin_heading, cos_heading) = self.heading.sin_cos();
        Self::assign_slots_for_shape(
            &self.shape,
            &self.center,
            cos_heading,
            sin_heading,
            unit_positions,
        )
    }

    fn assign_slots_for_shape(
        shape: &FormationShape,
        center: &Coord3D,
        cos_heading: Real,
        sin_heading: Real,
        unit_positions: &HashMap<ObjectID, Coord3D>,
    ) -> HashMap<ObjectID, usize> {
        let mut assignments = HashMap::with_capacity(unit_positions.len());
        let mut used_slots = vec![false; shape.slots.len()];

        // Convert unit positions to relative coordinates once without an intermediate map.
        let mut units: Vec<(ObjectID, Coord3D)> = Vec::with_capacity(unit_positions.len());
        for (&id, world_pos) in unit_positions {
            let local_x = world_pos.x - center.x;
            let local_y = world_pos.y - center.y;
            let local_z = world_pos.z - center.z;
            units.push((
                id,
                Coord3D::new(
                    local_x * cos_heading + local_y * sin_heading,
                    -local_x * sin_heading + local_y * cos_heading,
                    local_z,
                ),
            ));
        }

        // Sort units by priority (closest to formation center first).
        units.sort_by(|a, b| {
            let dist_a = Self::distance_sq(&a.1, &Coord3D::new(0.0, 0.0, 0.0));
            let dist_b = Self::distance_sq(&b.1, &Coord3D::new(0.0, 0.0, 0.0));
            dist_a
                .partial_cmp(&dist_b)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        // Assign each unit to nearest available slot.
        for (unit_id, unit_pos) in units {
            let mut best_slot = None;
            let mut best_distance_sq = Real::INFINITY;

            for (slot_pos, slot) in shape.slots.iter().enumerate() {
                if !used_slots[slot_pos] {
                    let distance_sq = Self::distance_sq(&slot.relative_position, &unit_pos);
                    if distance_sq < best_distance_sq {
                        best_distance_sq = distance_sq;
                        best_slot = Some((slot_pos, slot.index));
                    }
                }
            }

            if let Some((slot_pos, slot_index)) = best_slot {
                assignments.insert(unit_id, slot_index);
                used_slots[slot_pos] = true;
            }
        }

        assignments
    }

    /// Squared distance between two 3D points (avoids unnecessary sqrt in comparisons).
    #[inline]
    fn distance_sq(a: &Coord3D, b: &Coord3D) -> Real {
        let dx = a.x - b.x;
        let dy = a.y - b.y;
        let dz = a.z - b.z;
        dx * dx + dy * dy + dz * dz
    }
}

/// Formation calculator - main interface for formation calculations
pub struct FormationCalculator {
    /// Cached formation shapes
    shape_cache: HashMap<(FormationType, usize), FormationShape>,

    /// Default spacing
    default_spacing: Real,
}

impl FormationCalculator {
    /// Create new formation calculator
    pub fn new() -> Self {
        Self {
            shape_cache: HashMap::new(),
            default_spacing: DEFAULT_SPACING,
        }
    }

    /// Get or create formation shape
    pub fn get_shape(
        &mut self,
        formation_type: FormationType,
        unit_count: usize,
        spacing: Option<Real>,
    ) -> FormationShape {
        self.get_shape_ref(formation_type, unit_count, spacing)
            .clone()
    }

    fn get_shape_ref(
        &mut self,
        formation_type: FormationType,
        unit_count: usize,
        spacing: Option<Real>,
    ) -> &FormationShape {
        let spacing = spacing.unwrap_or(self.default_spacing);
        let key = (formation_type, unit_count);

        self.shape_cache.entry(key).or_insert_with(|| match formation_type {
            FormationType::None => {
                // No formation - units stay where they are
                FormationShape::create_scatter(unit_count, spacing, ScatterPattern::Random)
            }
            FormationType::Line => FormationShape::create_line(unit_count, spacing),
            FormationType::Column => FormationShape::create_column(unit_count, spacing),
            FormationType::Wedge => FormationShape::create_wedge(unit_count, spacing),
            FormationType::Box => FormationShape::create_box(unit_count, spacing),
            FormationType::Scatter => {
                FormationShape::create_scatter(unit_count, spacing, ScatterPattern::Random)
            }
            FormationType::Custom(_) => {
                // Custom formations would load from templates
                FormationShape::create_line(unit_count, spacing)
            }
        })
    }

    /// Create formation layout
    pub fn create_layout(
        &mut self,
        formation_type: FormationType,
        unit_positions: &HashMap<ObjectID, Coord3D>,
        heading: Real,
        spacing: Option<Real>,
    ) -> FormationResult<FormationLayout> {
        if unit_positions.is_empty() {
            return Err(FormationError::NoUnits);
        }

        let unit_count = unit_positions.len();
        // Calculate center of mass
        let center = self.calculate_center_of_mass(unit_positions);
        let (sin_heading, cos_heading) = heading.sin_cos();

        let shape = self.get_shape_ref(formation_type, unit_count, spacing);

        // Assign slots without cloning the cached shape twice.
        let assignments = PositionCalculator::assign_slots_for_shape(
            shape,
            &center,
            cos_heading,
            sin_heading,
            unit_positions,
        );

        // Calculate world positions for each unit using precomputed trig.
        let mut positions = HashMap::with_capacity(assignments.len());
        for (&unit_id, &slot_index) in &assignments {
            if let Some(slot) = shape.slots.get(slot_index) {
                let world_pos = PositionCalculator::transform_to_world_with_trig(
                    &center,
                    cos_heading,
                    sin_heading,
                    &slot.relative_position,
                );
                positions.insert(unit_id, world_pos);
            }
        }

        Ok(FormationLayout {
            center,
            heading,
            positions,
            shape: shape.clone(),
        })
    }

    /// Calculate center of mass for units
    fn calculate_center_of_mass(&self, unit_positions: &HashMap<ObjectID, Coord3D>) -> Coord3D {
        let mut sum_x = 0.0;
        let mut sum_y = 0.0;
        let mut sum_z = 0.0;
        let count = unit_positions.len() as Real;

        for pos in unit_positions.values() {
            sum_x += pos.x;
            sum_y += pos.y;
            sum_z += pos.z;
        }

        Coord3D::new(sum_x / count, sum_y / count, sum_z / count)
    }

    /// Calculate heading from current positions toward target
    pub fn calculate_heading_to_target(current_center: &Coord3D, target: &Coord3D) -> Real {
        let dx = target.x - current_center.x;
        let dy = target.y - current_center.y;
        dy.atan2(dx)
    }
}

impl Default for FormationCalculator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_position_calculator() {
        let shape = FormationShape::create_line(3, 50.0);
        let center = Coord3D::new(100.0, 100.0, 0.0);
        let calculator = PositionCalculator::new(shape.clone(), center, 0.0);

        let world_pos = calculator.calculate_world_position(&shape.slots[0]);
        assert!(world_pos.x != shape.slots[0].relative_position.x); // Should be transformed
    }

    #[test]
    fn test_formation_calculator() {
        let mut calculator = FormationCalculator::new();

        let mut positions = HashMap::new();
        positions.insert(100, Coord3D::new(0.0, 0.0, 0.0));
        positions.insert(101, Coord3D::new(10.0, 0.0, 0.0));
        positions.insert(102, Coord3D::new(20.0, 0.0, 0.0));

        let layout = calculator
            .create_layout(FormationType::Line, &positions, 0.0, None)
            .unwrap();

        assert_eq!(layout.positions.len(), 3);
    }

    #[test]
    fn test_heading_calculation() {
        let current = Coord3D::new(0.0, 0.0, 0.0);
        let target = Coord3D::new(10.0, 10.0, 0.0);

        let heading = FormationCalculator::calculate_heading_to_target(&current, &target);
        assert!(heading > 0.0); // Should point northeast
    }
}
