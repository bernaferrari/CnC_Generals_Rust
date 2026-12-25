use glam::{Quat, Vec3};
use std::collections::HashMap;

use super::rigid_body::{PhysicsBodyId, RigidBody};

/// Physics constraint trait
pub trait Constraint {
    fn solve(&mut self, bodies: &mut HashMap<PhysicsBodyId, RigidBody>, dt: f32);
}

/// Distance constraint - maintains a fixed distance between two bodies
pub struct DistanceConstraint {
    pub body_a: PhysicsBodyId,
    pub body_b: PhysicsBodyId,
    pub anchor_a: Vec3, // Local space anchor on body A
    pub anchor_b: Vec3, // Local space anchor on body B
    pub rest_distance: f32,
    pub compliance: f32, // Softness (0 = rigid, higher = softer)
}

impl DistanceConstraint {
    pub fn new(
        body_a: PhysicsBodyId,
        body_b: PhysicsBodyId,
        anchor_a: Vec3,
        anchor_b: Vec3,
        rest_distance: f32,
        compliance: f32,
    ) -> Self {
        Self {
            body_a,
            body_b,
            anchor_a,
            anchor_b,
            rest_distance,
            compliance,
        }
    }
}

impl Constraint for DistanceConstraint {
    fn solve(&mut self, bodies: &mut HashMap<PhysicsBodyId, RigidBody>, dt: f32) {
        let (Some(body_a), Some(body_b)) = (bodies.get(&self.body_a), bodies.get(&self.body_b))
        else {
            return;
        };

        let world_anchor_a = body_a.position + body_a.rotation * self.anchor_a;
        let world_anchor_b = body_b.position + body_b.rotation * self.anchor_b;

        let delta = world_anchor_b - world_anchor_a;
        let current_distance = delta.length();

        if current_distance < 0.0001 {
            return; // Avoid division by zero
        }

        let direction = delta / current_distance;
        let constraint_error = current_distance - self.rest_distance;

        // XPBD-style constraint solving with compliance
        let alpha = self.compliance / (dt * dt);

        // Calculate generalized inverse masses
        let r_a = world_anchor_a - body_a.position;
        let r_b = world_anchor_b - body_b.position;

        let w_a = body_a.inv_mass
            + (body_a.inv_inertia_world * r_a.cross(direction))
                .cross(r_a)
                .dot(direction);
        let w_b = body_b.inv_mass
            + (body_b.inv_inertia_world * r_b.cross(direction))
                .cross(r_b)
                .dot(direction);

        let w_sum = w_a + w_b;
        if w_sum < 0.0001 {
            return; // Both bodies are static
        }

        // Calculate lagrange multiplier.
        // Positive lambda pulls the bodies towards the rest distance when stretched.
        let lambda = constraint_error / (w_sum + alpha);

        // Apply position corrections
        if let Some(body_a) = bodies.get_mut(&self.body_a) {
            let correction_a = direction * lambda * body_a.inv_mass;
            body_a.position += correction_a;

            let angular_correction_a = body_a.inv_inertia_world * r_a.cross(direction * lambda);
            let angle_a = angular_correction_a.length();
            if angle_a > 0.0001 {
                let axis_a = angular_correction_a / angle_a;
                let delta_rot_a = Quat::from_axis_angle(axis_a, angle_a);
                body_a.rotation = (delta_rot_a * body_a.rotation).normalize();
            }
        }

        if let Some(body_b) = bodies.get_mut(&self.body_b) {
            let correction_b = direction * lambda * body_b.inv_mass;
            body_b.position -= correction_b;

            let angular_correction_b = body_b.inv_inertia_world * r_b.cross(direction * lambda);
            let angle_b = angular_correction_b.length();
            if angle_b > 0.0001 {
                let axis_b = angular_correction_b / angle_b;
                let delta_rot_b = Quat::from_axis_angle(axis_b, -angle_b);
                body_b.rotation = (delta_rot_b * body_b.rotation).normalize();
            }
        }
    }
}

