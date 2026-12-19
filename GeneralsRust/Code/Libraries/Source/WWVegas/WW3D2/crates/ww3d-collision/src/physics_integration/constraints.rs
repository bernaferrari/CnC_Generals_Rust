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

/// Hinge constraint - restricts rotation to one axis
pub struct HingeConstraint {
    pub body_a: PhysicsBodyId,
    pub body_b: PhysicsBodyId,
    pub anchor_a: Vec3,
    pub anchor_b: Vec3,
    pub axis_a: Vec3,    // Hinge axis in body A's local space
    pub axis_b: Vec3,    // Hinge axis in body B's local space
    pub compliance: f32, // XPBD compliance for soft joint behavior
    pub damping: f32,    // Velocity damping factor (0-1, higher = more damping)
}

impl HingeConstraint {
    pub fn new(
        body_a: PhysicsBodyId,
        body_b: PhysicsBodyId,
        anchor_a: Vec3,
        anchor_b: Vec3,
        axis_a: Vec3,
        axis_b: Vec3,
    ) -> Self {
        Self {
            body_a,
            body_b,
            anchor_a,
            anchor_b,
            axis_a,
            axis_b,
            compliance: 0.0, // Default to stiff hinge (0.0 compliance)
            damping: 0.1,    // Default moderate damping
        }
    }

    pub fn with_compliance(mut self, compliance: f32) -> Self {
        self.compliance = compliance;
        self
    }

    pub fn with_damping(mut self, damping: f32) -> Self {
        self.damping = damping.clamp(0.0, 1.0);
        self
    }
}

impl Constraint for HingeConstraint {
    fn solve(&mut self, bodies: &mut HashMap<PhysicsBodyId, RigidBody>, dt: f32) {
        let (Some(body_a), Some(body_b)) = (bodies.get(&self.body_a), bodies.get(&self.body_b))
        else {
            return;
        };

        // Part 1: Position constraint (keep anchors together)
        let world_anchor_a = body_a.position + body_a.rotation * self.anchor_a;
        let world_anchor_b = body_b.position + body_b.rotation * self.anchor_b;

        let delta = world_anchor_b - world_anchor_a;
        let distance = delta.length();

        if distance > 0.0001 {
            let direction = delta / distance;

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
            if w_sum > 0.0001 {
                // Use compliance-based solving for position (with minimal compliance for anchor)
                let position_compliance = 0.0000001; // Very stiff position constraint
                let alpha = position_compliance / (dt * dt);
                let lambda = -distance / (w_sum + alpha);

                if let Some(body_a) = bodies.get_mut(&self.body_a) {
                    body_a.position += direction * lambda * body_a.inv_mass;
                }

                if let Some(body_b) = bodies.get_mut(&self.body_b) {
                    body_b.position -= direction * lambda * body_b.inv_mass;
                }
            }
        }

        // Part 2: Orientation constraint (keep hinge axes aligned)
        // This is the primary constraint for hinge behavior
        let (Some(body_a), Some(body_b)) = (bodies.get(&self.body_a), bodies.get(&self.body_b))
        else {
            return;
        };

        let world_axis_a = body_a.rotation * self.axis_a;
        let world_axis_b = body_b.rotation * self.axis_b;

        // Calculate angular error as cross product of axes
        let angle_error = world_axis_a.cross(world_axis_b);
        let error_magnitude = angle_error.length();

        if error_magnitude > 0.001 {
            let correction_axis = angle_error.normalize();

            // XPBD-style compliance for angular constraint
            // Compliance parameter controls softness of the joint
            let alpha = self.compliance / (dt * dt);

            // Calculate effective inverse inertia for the constraint
            // Use trace (sum of diagonal) as scalar approximation of rotational inertia
            // inv_inertia_world is a 3x3 matrix, so inv_effective = (inv_a + inv_b)
            let inv_inertia_a = body_a.inv_inertia_world.x_axis.x
                + body_a.inv_inertia_world.y_axis.y
                + body_a.inv_inertia_world.z_axis.z;
            let inv_inertia_b = body_b.inv_inertia_world.x_axis.x
                + body_b.inv_inertia_world.y_axis.y
                + body_b.inv_inertia_world.z_axis.z;

            let total_inv_inertia = inv_inertia_a + inv_inertia_b;
            if total_inv_inertia < 0.0001 {
                return; // Both static
            }

            // Calculate impulse with compliance damping
            let lambda = -error_magnitude / (total_inv_inertia + alpha);

            // Apply angular impulses to both bodies
            let angular_impulse = correction_axis * lambda;

            if let Some(body_a) = bodies.get_mut(&self.body_a) {
                if body_a.inv_mass > 0.0 {
                    let world_inertia_inv = body_a.inv_inertia_world;
                    let angular_velocity = world_inertia_inv * angular_impulse;
                    let angle = angular_velocity.length();
                    if angle > 0.0001 {
                        let axis = angular_velocity / angle;
                        let delta_rot = Quat::from_axis_angle(axis, angle);
                        body_a.rotation = (delta_rot * body_a.rotation).normalize();
                    }
                }
            }

            if let Some(body_b) = bodies.get_mut(&self.body_b) {
                if body_b.inv_mass > 0.0 {
                    let world_inertia_inv = body_b.inv_inertia_world;
                    let angular_velocity = world_inertia_inv * (-angular_impulse);
                    let angle = angular_velocity.length();
                    if angle > 0.0001 {
                        let axis = angular_velocity / angle;
                        let delta_rot = Quat::from_axis_angle(axis, angle);
                        body_b.rotation = (delta_rot * body_b.rotation).normalize();
                    }
                }
            }

            // Part 3: Velocity damping to reduce oscillation
            // Apply damping impulses proportional to relative angular velocity along constraint axis
            if self.damping > 0.0001 {
                let (Some(body_a_ref), Some(body_b_ref)) =
                    (bodies.get(&self.body_a), bodies.get(&self.body_b))
                else {
                    return;
                };

                // Get the hinge axis in world space
                let hinge_axis_a = body_a_ref.rotation * self.axis_a;
                let hinge_axis_b = body_b_ref.rotation * self.axis_b;
                // Use average of both axes for consistency
                let hinge_axis = (hinge_axis_a + hinge_axis_b).normalize();

                // Calculate relative angular velocity
                let rel_angular_vel = body_b_ref.angular_velocity - body_a_ref.angular_velocity;
                // Component along the hinge axis
                let vel_along_axis = rel_angular_vel.dot(hinge_axis);

                // Only damp if there's angular velocity along the axis
                if vel_along_axis.abs() > 0.001 {
                    // Damping impulse opposes relative velocity
                    let damping_impulse = hinge_axis * (-vel_along_axis * self.damping);

                    // Apply damping to body A
                    if let Some(body_a_mut) = bodies.get_mut(&self.body_a) {
                        body_a_mut.angular_velocity +=
                            body_a_mut.inv_inertia_world * damping_impulse;
                    }

                    // Apply damping to body B (opposite direction)
                    if let Some(body_b_mut) = bodies.get_mut(&self.body_b) {
                        body_b_mut.angular_velocity -=
                            body_b_mut.inv_inertia_world * damping_impulse;
                    }
                }
            }
        }
    }
}
