//! Reconstruct selected immutable LocomotorTemplate facts without entering a state.
//! CPP LocomotorSet::xfer creates the named template before Locomotor::xfer
//! overlays mutable motion/pose. No phase seed, events or physics writes here.
use super::LocomotorDefinition;

pub(crate) fn apply_host_locomotor_template_facts(
    object: &mut crate::game_logic::object::Object,
    binding: &LocomotorDefinition,
) {
    object.locomotor.selected_locomotor_definition = Some(*binding);
    object.locomotor.min_speed = binding.min_speed;
    object.locomotor.min_turn_speed = binding.min_turn_speed;
    object.locomotor.loco_behavior_z = binding.behavior_z;
    object.locomotor.loco_appearance = binding.appearance;
    object.vision.airborne_targeting_height = binding.airborne_targeting_height;
    object.locomotor.downhill_only = binding.downhill_only;
    object.locomotor.speed_limit_z = binding.speed_limit_z;
    object.locomotor.circling_radius = binding.circling_radius;
    object.locomotor.max_thrust_angle = binding.max_thrust_angle;
    object.locomotor.turn_pivot_offset = binding.turn_pivot_offset;
    object.physics_motion.stick_to_ground = binding.stick_to_ground;
    object.locomotor.locomotor_surfaces = binding.locomotor_surfaces;
    object.locomotor.wander_width_factor = binding.wander_width_factor;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};

    #[test]
    fn locomotor_template_facts_restore_is_complete_and_inert() {
        let binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(
            "BasicHumanLocomotor",
        )
        .expect("authored locomotor");
        let mut template = ThingTemplate::new("FactReceiver");
        template.add_kind_of(KindOf::Infantry);
        let mut object = Object::new(template, ObjectId(1), Team::USA);
        object.locomotor.wander_angle_offset = 0.37;
        object.locomotor.wander_offset_increment = 0.08;
        object.locomotor.wander_offset_increasing = true;
        object.locomotor.braking_factor = 0.7;
        object.locomotor.is_braking = true;
        object.physics.pending_velocity_change = glam::Vec3::new(1.0, 2.0, 3.0);
        object.movement.velocity = glam::Vec3::new(4.0, 5.0, 6.0);
        object.movement.max_speed = 123.0;
        object.navigation.requested_destination = Some(glam::Vec3::new(100.0, 0.0, 200.0));
        object.navigation.path_goal_position = Some(glam::Vec3::new(80.0, 0.0, 190.0));
        object.navigation.path_timestamp = 21;
        object.set_movement_goal_object(Some(ObjectId(2)));
        apply_host_locomotor_template_facts(&mut object, &binding);
        assert_eq!(object.locomotor.min_speed, binding.min_speed);
        assert_eq!(object.locomotor.min_turn_speed, binding.min_turn_speed);
        assert_eq!(object.locomotor.loco_behavior_z, binding.behavior_z);
        assert_eq!(object.locomotor.loco_appearance, binding.appearance);
        assert_eq!(object.locomotor.selected_locomotor_definition, Some(binding));
        assert_eq!(object.vision.airborne_targeting_height, binding.airborne_targeting_height);
        assert_eq!(object.locomotor.downhill_only, binding.downhill_only);
        assert_eq!(
            object
                .locomotor.selected_locomotor_definition
                .unwrap()
                .max_lift_damaged,
            binding.max_lift_damaged
        );
        assert_eq!(object.locomotor.speed_limit_z, binding.speed_limit_z);
        assert_eq!(object.locomotor.circling_radius, binding.circling_radius);
        assert_eq!(object.locomotor.max_thrust_angle, binding.max_thrust_angle);
        assert_eq!(object.locomotor.turn_pivot_offset, binding.turn_pivot_offset);
        assert_eq!(object.physics_motion.stick_to_ground, binding.stick_to_ground);
        assert_eq!(object.locomotor.locomotor_surfaces, binding.locomotor_surfaces);
        assert_eq!(object.locomotor.wander_width_factor, binding.wander_width_factor);
        assert_eq!(object.locomotor.wander_angle_offset, 0.37);
        assert_eq!(object.locomotor.wander_offset_increment, 0.08);
        assert!(object.locomotor.wander_offset_increasing);
        assert_eq!(object.locomotor.braking_factor, 0.7);
        assert!(object.locomotor.is_braking);
        assert_eq!(object.physics.pending_velocity_change, glam::Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(object.movement.velocity, glam::Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(object.movement.max_speed, 123.0);
        assert_eq!(
            object.navigation.requested_destination,
            Some(glam::Vec3::new(100.0, 0.0, 200.0))
        );
        assert_eq!(
            object.navigation.path_goal_position,
            Some(glam::Vec3::new(80.0, 0.0, 190.0))
        );
        assert_eq!(object.navigation.path_timestamp, 21);
        assert_eq!(object.movement_goal_object(), Some(ObjectId(2)));
    }
}
