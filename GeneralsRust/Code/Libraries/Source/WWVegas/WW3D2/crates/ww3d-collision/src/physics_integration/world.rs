use glam::Vec3;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;

use super::constraints::Constraint;
use super::rigid_body::{PhysicsBodyId, RigidBody, RigidBodyDesc};
use super::types::{
    Collision, CollisionEvent, CollisionEventType, ContactManifold, PhysicsStats, Quaternion,
    RayCastHit,
};

type CollisionCallback = Box<dyn FnMut(&CollisionEvent) + Send>;
type SpatialGridBody<'a> = (PhysicsBodyId, &'a RigidBody);
type SpatialGrid<'a> = std::collections::HashMap<(i32, i32, i32), Vec<SpatialGridBody<'a>>>;

/// Physics world containing all physics objects
pub struct PhysicsWorld {
    pub(super) bodies: HashMap<PhysicsBodyId, RigidBody>,
    pub(super) constraints: Vec<Box<dyn Constraint>>,
    pub(super) gravity: Vec3,
    time_step: f32,
    sub_steps: u32,
    stats: PhysicsStats,
    contact_cache: Vec<ContactManifold>,
    collision_events: Vec<CollisionEvent>,
    collision_callback: Option<CollisionCallback>,
    next_body_id: AtomicU64,
}

impl PhysicsWorld {
    /// Create a new physics world
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self {
            bodies: HashMap::new(),
            constraints: Vec::new(),
            gravity: Vec3::new(0.0, -9.81, 0.0),
            time_step: 1.0 / 60.0, // 60 FPS
            sub_steps: 8,
            stats: PhysicsStats::default(),
            contact_cache: Vec::new(),
            collision_events: Vec::new(),
            collision_callback: None,
            next_body_id: AtomicU64::new(1),
        }
    }

    /// Set collision callback for handling collision events
    pub fn set_collision_callback<F>(&mut self, callback: F)
    where
        F: FnMut(&CollisionEvent) + Send + 'static,
    {
        self.collision_callback = Some(Box::new(callback));
    }

    /// Get collision events from the last step
    pub fn get_collision_events(&self) -> &[CollisionEvent] {
        &self.collision_events
    }

    /// Clear collision events
    pub fn clear_collision_events(&mut self) {
        self.collision_events.clear();
    }

    /// Create a rigid body
    pub fn create_body(&mut self, desc: RigidBodyDesc) -> PhysicsBodyId {
        let id = PhysicsBodyId::next(&self.next_body_id);
        let body = RigidBody::new(desc, id);
        self.bodies.insert(id, body);
        id
    }

    /// Remove a rigid body
    pub fn remove_body(&mut self, id: PhysicsBodyId) {
        self.bodies.remove(&id);
    }

    /// Get a rigid body (mutable access)
    pub fn get_body_mut(&mut self, id: PhysicsBodyId) -> Option<&mut RigidBody> {
        self.bodies.get_mut(&id)
    }

    /// Get a rigid body (read-only access)
    pub fn get_body(&self, id: PhysicsBodyId) -> Option<&RigidBody> {
        self.bodies.get(&id)
    }

    /// Add a constraint
    pub fn add_constraint(&mut self, constraint: Box<dyn Constraint>) {
        self.constraints.push(constraint);
    }

    /// Step the physics simulation
    pub fn step(&mut self) {
        let dt = self.time_step / self.sub_steps as f32;

        // Clear previous frame's collision events
        self.collision_events.clear();

        for _ in 0..self.sub_steps {
            // Apply forces
            self.apply_forces(dt);

            // Integrate velocities
            self.integrate_velocities(dt);

            // Detect collisions
            let collisions = self.detect_collisions();

            // Process collision events and update contact cache
            self.process_collision_events(&collisions);

            // Solve constraints
            self.solve_constraints(dt, &collisions);

            // Integrate positions
            self.integrate_positions(dt);

            // Update sleep states
            self.update_sleep_states(dt);
        }

        // Age and cleanup contact cache
        self.update_contact_cache();

        // Update statistics
        self.stats.bodies = self.bodies.len();
        self.stats.constraints = self.constraints.len();
        self.stats.sleeping_bodies = self.bodies.values().filter(|b| b.is_sleeping).count();
        self.stats.active_contacts = self.contact_cache.len();
    }

    /// Process collision events and generate enter/stay/exit events
    fn process_collision_events(&mut self, collisions: &[Collision]) {
        #[allow(dead_code)] // Contact caching threshold (future optimization)
        const MAX_CONTACT_DISTANCE: f32 = 0.1;

        // Mark all cached contacts as not updated this frame
        for contact in &mut self.contact_cache {
            contact.frame_count = 0;
        }

        // Process new collisions
        for collision in collisions {
            let pair_key = if collision.body_a.0 < collision.body_b.0 {
                (collision.body_a, collision.body_b)
            } else {
                (collision.body_b, collision.body_a)
            };

            // Check if this contact already exists in cache
            let mut found_existing = false;
            for cached_contact in &mut self.contact_cache {
                if (cached_contact.body_a, cached_contact.body_b) == pair_key {
                    // Update existing contact
                    cached_contact.contact_point = collision.contact_point;
                    cached_contact.normal = collision.normal;
                    cached_contact.penetration = collision.penetration;
                    cached_contact.frame_count = 1;
                    found_existing = true;

                    // Generate "Stay" event
                    let event = CollisionEvent {
                        event_type: CollisionEventType::Stay,
                        body_a: collision.body_a,
                        body_b: collision.body_b,
                        contact_point: collision.contact_point,
                        normal: collision.normal,
                        penetration: collision.penetration,
                    };
                    self.collision_events.push(event.clone());

                    // Call callback if set
                    if let Some(callback) = &mut self.collision_callback {
                        callback(&event);
                    }
                    break;
                }
            }

            if !found_existing {
                // New contact - add to cache
                self.contact_cache.push(ContactManifold {
                    body_a: pair_key.0,
                    body_b: pair_key.1,
                    contact_point: collision.contact_point,
                    normal: collision.normal,
                    penetration: collision.penetration,
                    frame_count: 1,
                    normal_impulse: 0.0, // Start with no cached impulse
                    friction_impulse: 0.0,
                });

                // Generate "Enter" event
                let event = CollisionEvent {
                    event_type: CollisionEventType::Enter,
                    body_a: collision.body_a,
                    body_b: collision.body_b,
                    contact_point: collision.contact_point,
                    normal: collision.normal,
                    penetration: collision.penetration,
                };
                self.collision_events.push(event.clone());

                // Call callback if set
                if let Some(callback) = &mut self.collision_callback {
                    callback(&event);
                }
            }
        }

        // Generate "Exit" events for contacts that were not updated
        // Pre-allocate based on contact cache size (worst case: all contacts exit)
        let mut exit_events = Vec::with_capacity(self.contact_cache.len());
        for contact in &self.contact_cache {
            if contact.frame_count == 0 {
                exit_events.push(CollisionEvent {
                    event_type: CollisionEventType::Exit,
                    body_a: contact.body_a,
                    body_b: contact.body_b,
                    contact_point: contact.contact_point,
                    normal: contact.normal,
                    penetration: contact.penetration,
                });
            }
        }

        for event in exit_events {
            self.collision_events.push(event.clone());
            if let Some(callback) = &mut self.collision_callback {
                callback(&event);
            }
        }
    }

    /// Update and cleanup contact cache
    fn update_contact_cache(&mut self) {
        // Remove contacts that haven't been updated (they've exited)
        self.contact_cache.retain(|contact| contact.frame_count > 0);
    }

    /// Apply forces to all bodies
    fn apply_forces(&mut self, dt: f32) {
        for body in self.bodies.values_mut() {
            if body.inv_mass > 0.0 && !body.is_sleeping {
                // Apply gravity
                body.force += self.gravity / body.inv_mass;

                // Apply damping
                body.linear_velocity *= 1.0 - body.linear_damping * dt;
                body.angular_velocity *= 1.0 - body.angular_damping * dt;
            }
        }
    }

    /// Update sleep states for all bodies
    fn update_sleep_states(&mut self, dt: f32) {
        // Thresholds are for velocity magnitude squared (note: checked with v²)
        // Original values were too high (11.0 → sqrt=3.3 units/sec) preventing sleep
        // Reduced to 2.0 (sqrt=1.41 units/sec) for reasonable sleep behavior
        const SLEEP_VELOCITY_THRESHOLD: f32 = 2.0;
        const SLEEP_ANGULAR_THRESHOLD: f32 = 2.0;
        const SLEEP_TIME_THRESHOLD: f32 = 0.5;

        for body in self.bodies.values_mut() {
            if body.inv_mass == 0.0 {
                continue; // Static bodies don't sleep
            }

            let linear_speed_sq = body.linear_velocity.length_squared();
            let angular_speed_sq = body.angular_velocity.length_squared();

            if linear_speed_sq < SLEEP_VELOCITY_THRESHOLD * SLEEP_VELOCITY_THRESHOLD
                && angular_speed_sq < SLEEP_ANGULAR_THRESHOLD * SLEEP_ANGULAR_THRESHOLD
            {
                body.sleep_timer += dt;
                if body.sleep_timer > SLEEP_TIME_THRESHOLD {
                    body.is_sleeping = true;
                    body.linear_velocity = Vec3::ZERO;
                    body.angular_velocity = Vec3::ZERO;
                }
            } else {
                body.sleep_timer = 0.0;
                body.is_sleeping = false;
            }
        }
    }

    /// Integrate velocities
    fn integrate_velocities(&mut self, dt: f32) {
        for body in self.bodies.values_mut() {
            if body.inv_mass > 0.0 && !body.is_sleeping {
                // Integrate linear velocity
                body.linear_velocity += body.force * body.inv_mass * dt;

                // Integrate angular velocity using world-space inertia tensor
                body.angular_velocity += body.inv_inertia_world * body.torque * dt;
            }

            // Clear forces
            body.force = Vec3::ZERO;
            body.torque = Vec3::ZERO;
        }
    }

    /// Integrate positions
    fn integrate_positions(&mut self, dt: f32) {
        for body in self.bodies.values_mut() {
            if body.is_sleeping {
                continue;
            }

            // Integrate position
            body.position += body.linear_velocity * dt;

            // Integrate rotation using proper angular velocity integration
            if body.angular_velocity.length_squared() > 0.0 {
                let angle = body.angular_velocity.length() * dt;
                let axis = body.angular_velocity.normalize();
                let delta_rotation = Quaternion::from_axis_angle(axis, angle);
                body.rotation = (delta_rotation * body.rotation).normalize();
            }

            // Update transform matrix and world-space inertia tensor
            body.update_transform();
            body.update_world_inertia_tensor();
        }
    }

    /// Detect collisions between all bodies
    fn detect_collisions(&self) -> Vec<Collision> {
        // Pre-allocate based on typical collision density
        // Most games have collision count ~= 0.5-2x number of bodies
        let estimated_collisions = self.bodies.len().saturating_mul(2) / 3;
        let mut collisions = Vec::with_capacity(estimated_collisions);

        // Broad phase: build spatial hash grid
        let cell_size = 5.0; // Adjust based on typical object size
        let mut spatial_grid: SpatialGrid = HashMap::new();

        for (id, body) in &self.bodies {
            // Calculate grid cell
            let grid_x = (body.position.x / cell_size).floor() as i32;
            let grid_y = (body.position.y / cell_size).floor() as i32;
            let grid_z = (body.position.z / cell_size).floor() as i32;

            // Insert into grid (check 27 cells for broad objects)
            // Use saturating arithmetic to prevent overflow at boundaries
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let key = (
                            grid_x.saturating_add(dx),
                            grid_y.saturating_add(dy),
                            grid_z.saturating_add(dz),
                        );
                        spatial_grid.entry(key).or_default().push((*id, body));
                    }
                }
            }
        }

        // Narrow phase: test pairs in same cells
        let mut tested_pairs = std::collections::HashSet::new();

        for cell_bodies in spatial_grid.values() {
            for i in 0..cell_bodies.len() {
                for j in (i + 1)..cell_bodies.len() {
                    let (id_a, body_a) = cell_bodies[i];
                    let (id_b, body_b) = cell_bodies[j];

                    // Skip if already tested
                    let pair = if id_a.0 < id_b.0 {
                        (id_a, id_b)
                    } else {
                        (id_b, id_a)
                    };

                    if !tested_pairs.insert(pair) {
                        continue;
                    }

                    // Skip if both bodies are static
                    if body_a.inv_mass == 0.0 && body_b.inv_mass == 0.0 {
                        continue;
                    }

                    // Skip if both bodies are sleeping (optimization)
                    if body_a.is_sleeping && body_b.is_sleeping {
                        continue;
                    }

                    // Test collision between bodies
                    if let Some(collision) = body_a.collide_with(body_b) {
                        collisions.push(Collision {
                            body_a: id_a,
                            body_b: id_b,
                            contact_point: collision.contact_point,
                            normal: collision.normal,
                            penetration: collision.penetration,
                        });
                    }
                }
            }
        }

        collisions
    }

    /// Solve constraints and handle collisions
    fn solve_constraints(&mut self, dt: f32, collisions: &[Collision]) {
        // Solve collision constraints
        for collision in collisions {
            if collision.body_a == collision.body_b {
                continue;
            }

            if let [Some(body_a), Some(body_b)] = self
                .bodies
                .get_disjoint_mut([&collision.body_a, &collision.body_b])
            {
                Self::solve_collision(body_a, body_b, collision);
            }
        }

        // Solve other constraints with multiple iterations for convergence
        // Industry standard: 4 iterations provides good stability/performance tradeoff
        const CONSTRAINT_ITERATIONS: usize = 4;
        for _ in 0..CONSTRAINT_ITERATIONS {
            for constraint in &mut self.constraints {
                constraint.solve(&mut self.bodies, dt);
            }
        }
    }

    /// Solve a collision between two bodies
    fn solve_collision(body_a: &mut RigidBody, body_b: &mut RigidBody, collision: &Collision) {
        // Wake up sleeping bodies
        body_a.is_sleeping = false;
        body_a.sleep_timer = 0.0;
        body_b.is_sleeping = false;
        body_b.sleep_timer = 0.0;

        // Calculate relative velocity at contact point
        let r_a = collision.contact_point - body_a.position;
        let r_b = collision.contact_point - body_b.position;

        let vel_a = body_a.linear_velocity + body_a.angular_velocity.cross(r_a);
        let vel_b = body_b.linear_velocity + body_b.angular_velocity.cross(r_b);
        let relative_vel = vel_b - vel_a;

        // Calculate impulse
        let vel_along_normal = relative_vel.dot(collision.normal);

        if vel_along_normal > 0.0 {
            return; // Bodies are separating
        }

        // Calculate restitution and friction coefficients
        let restitution = (body_a.restitution + body_b.restitution) * 0.5;
        let friction = (body_a.friction + body_b.friction) * 0.5;

        // Calculate impulse scalar using proper inertia tensors
        let r_a_cross_n = r_a.cross(collision.normal);
        let r_b_cross_n = r_b.cross(collision.normal);

        let angular_effect_a = (body_a.inv_inertia_world * r_a_cross_n)
            .cross(r_a)
            .dot(collision.normal);
        let angular_effect_b = (body_b.inv_inertia_world * r_b_cross_n)
            .cross(r_b)
            .dot(collision.normal);

        let impulse_scalar = -(1.0 + restitution) * vel_along_normal
            / (body_a.inv_mass + body_b.inv_mass + angular_effect_a + angular_effect_b);

        // Apply impulse
        let impulse = collision.normal * impulse_scalar;

        body_a.linear_velocity -= impulse * body_a.inv_mass;
        body_a.angular_velocity -= body_a.inv_inertia_world * r_a.cross(impulse);

        body_b.linear_velocity += impulse * body_b.inv_mass;
        body_b.angular_velocity += body_b.inv_inertia_world * r_b.cross(impulse);

        // Solve penetration
        let percent = 0.8; // Penetration percentage to correct
        let slop = 0.01; // Penetration allowance

        let correction = collision.normal * (collision.penetration - slop).max(0.0) * percent
            / (body_a.inv_mass + body_b.inv_mass);

        body_a.position -= correction * body_a.inv_mass;
        body_b.position += correction * body_b.inv_mass;

        // Apply friction
        let tangent_vel = relative_vel - collision.normal * vel_along_normal;
        if tangent_vel.length_squared() > 0.001 {
            let tangent = tangent_vel.normalize();

            let r_a_cross_t = r_a.cross(tangent);
            let r_b_cross_t = r_b.cross(tangent);

            let angular_effect_a_t = (body_a.inv_inertia_world * r_a_cross_t)
                .cross(r_a)
                .dot(tangent);
            let angular_effect_b_t = (body_b.inv_inertia_world * r_b_cross_t)
                .cross(r_b)
                .dot(tangent);

            let friction_impulse_scalar = -tangent_vel.dot(tangent)
                / (body_a.inv_mass + body_b.inv_mass + angular_effect_a_t + angular_effect_b_t);

            let friction_impulse = tangent * friction_impulse_scalar.min(impulse_scalar * friction);

            body_a.linear_velocity -= friction_impulse * body_a.inv_mass;
            body_a.angular_velocity -= body_a.inv_inertia_world * r_a.cross(friction_impulse);

            body_b.linear_velocity += friction_impulse * body_b.inv_mass;
            body_b.angular_velocity += body_b.inv_inertia_world * r_b.cross(friction_impulse);
        }
    }

    /// Cast a ray through the physics world
    pub fn ray_cast(&self, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<RayCastHit> {
        let mut closest_hit: Option<RayCastHit> = None;
        let mut closest_distance = max_distance;

        for (id, body) in &self.bodies {
            if let Some(hit) = body.ray_cast(origin, direction, closest_distance)
                && hit.distance < closest_distance
            {
                closest_hit = Some(RayCastHit {
                    body: *id,
                    point: hit.point,
                    normal: hit.normal,
                    distance: hit.distance,
                });
                closest_distance = hit.distance;
            }
        }

        closest_hit
    }

    /// Get physics statistics
    pub fn get_stats(&self) -> &PhysicsStats {
        &self.stats
    }

    /// Detect simulation islands (connected components of rigid bodies)
    #[allow(dead_code)] // Future optimization: parallel island simulation
    fn detect_islands(&self) -> Vec<Vec<PhysicsBodyId>> {
        use std::collections::HashSet;

        let mut visited = HashSet::new();
        // Pre-allocate islands vector: typically 1-5 islands per physics world
        let mut islands = Vec::with_capacity(3);

        // Helper function to do depth-first search
        fn dfs(
            body_id: PhysicsBodyId,
            _bodies: &HashMap<PhysicsBodyId, RigidBody>,
            contact_cache: &[ContactManifold],
            visited: &mut HashSet<PhysicsBodyId>,
            island: &mut Vec<PhysicsBodyId>,
        ) {
            if visited.contains(&body_id) {
                return;
            }

            visited.insert(body_id);
            island.push(body_id);

            // Find all bodies connected to this one via contacts
            for contact in contact_cache {
                if contact.body_a == body_id {
                    dfs(contact.body_b, _bodies, contact_cache, visited, island);
                } else if contact.body_b == body_id {
                    dfs(contact.body_a, _bodies, contact_cache, visited, island);
                }
            }
        }

        // Process each body
        for (&body_id, body) in &self.bodies {
            // Skip static bodies (they don't need simulation)
            if body.inv_mass == 0.0 {
                continue;
            }

            // Skip already visited bodies
            if visited.contains(&body_id) {
                continue;
            }

            // Create new island: pre-allocate based on typical island size (3-10 bodies)
            let mut island = Vec::with_capacity(8);
            dfs(
                body_id,
                &self.bodies,
                &self.contact_cache,
                &mut visited,
                &mut island,
            );

            if !island.is_empty() {
                islands.push(island);
            }
        }

        islands
    }

    /// Apply external force to a body
    pub fn apply_force(&mut self, body_id: PhysicsBodyId, force: Vec3) {
        if let Some(body) = self.bodies.get_mut(&body_id) {
            body.force += force;
            body.is_sleeping = false;
            body.sleep_timer = 0.0;
        }
    }

    /// Apply impulse to a body at a point
    pub fn apply_impulse_at_point(&mut self, body_id: PhysicsBodyId, impulse: Vec3, point: Vec3) {
        if let Some(body) = self.bodies.get_mut(&body_id) {
            body.linear_velocity += impulse * body.inv_mass;
            let r = point - body.position;
            body.angular_velocity += body.inv_inertia_world * r.cross(impulse);
            body.is_sleeping = false;
            body.sleep_timer = 0.0;
        }
    }

    /// Apply torque to a body
    pub fn apply_torque(&mut self, body_id: PhysicsBodyId, torque: Vec3) {
        if let Some(body) = self.bodies.get_mut(&body_id) {
            body.torque += torque;
            body.is_sleeping = false;
            body.sleep_timer = 0.0;
        }
    }

    /// Set gravity
    pub fn set_gravity(&mut self, gravity: Vec3) {
        self.gravity = gravity;
    }

    /// Get gravity
    pub fn get_gravity(&self) -> Vec3 {
        self.gravity
    }

    /// Set time step
    pub fn set_time_step(&mut self, time_step: f32) {
        self.time_step = time_step;
    }

    /// Get time step
    pub fn get_time_step(&self) -> f32 {
        self.time_step
    }

    /// Set sub-steps
    pub fn set_sub_steps(&mut self, sub_steps: u32) {
        self.sub_steps = sub_steps;
    }

    /// Get sub-steps
    pub fn get_sub_steps(&self) -> u32 {
        self.sub_steps
    }
}
