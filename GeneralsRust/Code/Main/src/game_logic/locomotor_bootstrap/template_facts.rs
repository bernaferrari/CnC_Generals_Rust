//! Reconstruct selected immutable LocomotorTemplate facts without entering a state.
//! CPP LocomotorSet::xfer creates the named template before Locomotor::xfer
//! overlays mutable motion/pose. No phase seed, events or physics writes here.
use super::LocomotorBinding;

pub(crate) fn apply_host_locomotor_template_facts(
    object: &mut crate::game_logic::object::Object,
    binding: &LocomotorBinding,
) {
    object.motion.locomotor.selected_locomotor_definition = Some(binding.clone());
    object.motion.locomotor.min_speed = binding.min_speed;
    object.motion.locomotor.min_turn_speed = binding.min_turn_speed;
    object.motion.locomotor.loco_behavior_z = binding.behavior_z;
    object.motion.locomotor.loco_appearance = binding.appearance;
    object.sensors.vision.airborne_targeting_height = binding.airborne_targeting_height;
    object.motion.locomotor.downhill_only = binding.downhill_only;
    object.motion.locomotor.speed_limit_z = binding.speed_limit_z;
    object.motion.locomotor.circling_radius = binding.circling_radius;
    object.motion.locomotor.max_thrust_angle = binding.max_thrust_angle;
    object.motion.locomotor.turn_pivot_offset = binding.turn_pivot_offset;
    object.motion.physics_motion.stick_to_ground = binding.stick_to_ground;
    object.motion.locomotor.locomotor_surfaces = binding.locomotor_surfaces;
    object.motion.locomotor.wander_width_factor = binding.wander_width_factor;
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
        object.motion.locomotor.wander_angle_offset = 0.37;
        object.motion.locomotor.wander_offset_increment = 0.08;
        object.motion.locomotor.wander_offset_increasing = true;
        object.motion.locomotor.braking_factor = 0.7;
        object.motion.locomotor.is_braking = true;
        object.motion.physics.pending_velocity_change = glam::Vec3::new(1.0, 2.0, 3.0);
        object.movement.velocity = glam::Vec3::new(4.0, 5.0, 6.0);
        object.movement.max_speed = 123.0;
        object.motion.navigation.requested_destination = Some(glam::Vec3::new(100.0, 0.0, 200.0));
        object.motion.navigation.path_goal_position = Some(glam::Vec3::new(80.0, 0.0, 190.0));
        object.motion.navigation.path_timestamp = 21;
        object.set_movement_goal_object(Some(ObjectId(2)));
        apply_host_locomotor_template_facts(&mut object, &binding);
        assert_eq!(object.motion.locomotor.min_speed, binding.min_speed);
        assert_eq!(object.motion.locomotor.min_turn_speed, binding.min_turn_speed);
        assert_eq!(object.motion.locomotor.loco_behavior_z, binding.behavior_z);
        assert_eq!(object.motion.locomotor.loco_appearance, binding.appearance);
        assert_eq!(
            object
                .motion
                .locomotor
                .selected_locomotor_definition
                .as_ref(),
            Some(&binding)
        );
        assert_eq!(
            object.sensors.vision.airborne_targeting_height,
            binding.airborne_targeting_height
        );
        assert_eq!(object.motion.locomotor.downhill_only, binding.downhill_only);
        assert_eq!(
            object
                .motion
                .locomotor
                .selected_locomotor_definition
                .as_deref()
                .unwrap()
                .max_lift_damaged,
            binding.max_lift_damaged
        );
        assert_eq!(object.motion.locomotor.speed_limit_z, binding.speed_limit_z);
        assert_eq!(object.motion.locomotor.circling_radius, binding.circling_radius);
        assert_eq!(object.motion.locomotor.max_thrust_angle, binding.max_thrust_angle);
        assert_eq!(object.motion.locomotor.turn_pivot_offset, binding.turn_pivot_offset);
        assert_eq!(object.motion.physics_motion.stick_to_ground, binding.stick_to_ground);
        assert_eq!(object.motion.locomotor.locomotor_surfaces, binding.locomotor_surfaces);
        assert_eq!(object.motion.locomotor.wander_width_factor, binding.wander_width_factor);
        assert_eq!(object.motion.locomotor.wander_angle_offset, 0.37);
        assert_eq!(object.motion.locomotor.wander_offset_increment, 0.08);
        assert!(object.motion.locomotor.wander_offset_increasing);
        assert_eq!(object.motion.locomotor.braking_factor, 0.7);
        assert!(object.motion.locomotor.is_braking);
        assert_eq!(object.motion.physics.pending_velocity_change, glam::Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(object.movement.velocity, glam::Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(object.movement.max_speed, 123.0);
        assert_eq!(
            object.motion.navigation.requested_destination,
            Some(glam::Vec3::new(100.0, 0.0, 200.0))
        );
        assert_eq!(
            object.motion.navigation.path_goal_position,
            Some(glam::Vec3::new(80.0, 0.0, 190.0))
        );
        assert_eq!(object.motion.navigation.path_timestamp, 21);
        assert_eq!(object.movement_goal_object(), Some(ObjectId(2)));
    }
}
