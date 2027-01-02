//! Passive responses for contacts admitted by the world partition.
//! Accumulate before committing so crowded objects never move once per neighbor.
use super::super::*;
use super::motion_sweep::WalkerCells;
use super::contact_geometry::{GUN_OWNER_DRIFT, Hull, TrafficShape};
use super::contact_policy::{GroundRole, collidable, pair_allowed, separate_traffic};
use super::movement_support::valid_movement_terrain_at;
use generals_sim::pathfinding::PathfindLayerEnum;

/// World units per tick that crowded friends drift apart.
const ELBOW: f32 = 0.3;
const MARCH_LIMIT: f32 = 1.8;

// A walker caught on a moving bumper must also step toward a shoulder.
// Otherwise the minimum separating normal carries them in front of the
// vehicle forever. Keep the normal correction and add at most one stride
// of lateral movement. Side contacts and receding hulls need no help.
fn step_off_bumper(push: Vec3, offset: Vec3, stride: Vec3) -> Vec3 {
    if push.dot(stride) <= 0. {
        return push;
    }
    let distance = stride.length();
    let forward = stride / distance;
    let across = Vec3::new(-forward.z, 0., forward.x);
    let extra = (push.dot(forward) - push.dot(across).abs()).clamp(0., distance);
    let side = if offset.dot(across) > 0. { across } else { -across };
    push + side * extra
}

#[derive(Default)]
pub(super) struct WorldContacts {
    changes: std::collections::BTreeMap<u32, Correction>,
    pinned: Vec<(ObjectId, ObjectId)>,
    /// The most recent `receive` queued a positional correction.
    separated: bool,
}

struct Correction {
    actor: std::sync::Arc<()>,
    start: Vec3,
    push: Vec3,
    // Only physical contacts exchange velocity. Spacing corrections and
    // turret clearance must never accelerate a vehicle.
    impulse_step: Vec3,
    yielded: f32,
    limit: f32,
    rolling: bool,
}

enum Body {
    Flying,
    Walker(f32),
    Chassis,
    Loose(generals_sim::material::PhysicalProfile),
    FixedStone(f32),
}

impl Body {
    fn of(o: &Object, frame: u32, surface: Option<&crate::game_logic::ground_surface::GroundSurface>) -> Option<Self> {
        // The death owner still retires a crushed hull. Until then a
        // grounded hulk or fallen trunk can slide like other loose bodies.
        if (o.loose_remnant() || o.motion.loose.is_some())
            && !o.status.no_collisions
            && !o.is_kind_of(KindOf::NoCollide)
            && !o.status.destroyed
            && !o.is_physics_held()
            && o.transit.contained_by.is_none()
            && frame >= o.motion.collision.ignore_collisions_until_frame
            && (o.get_position().y - o.motion.surface.ground_height).abs() < 0.05
        {
            return Some(Self::Loose(o.physical_profile(surface, frame)));
        }
        if o.status.destroyed
            || !collidable(o, frame)
            || o.is_kind_of(KindOf::Projectile)
            || o.is_physics_held()
        {
            return None;
        }
        if o.is_kind_of(KindOf::Aircraft) {
            // Landing gear, parked aircraft and carried loads stay with their owners.
            return super::contact_policy::free_flight(o).then_some(Self::Flying);
        }
        if o.motion.navigation.allow_invalid_position
            || (o.is_kind_of(KindOf::Immobile) && o.motion.pathfind_layer != PathfindLayerEnum::Ground as u8)
            || (o.get_position().y - o.motion.surface.ground_height).abs() > 0.05
        {
            return None;
        }
        if o.is_kind_of(KindOf::Immobile) {
            // Retail decorative clusters have a unit sphere even when the
            // template has no obstacle volume. Preserve real authored hulls.
            let shape = o.geometry_info();
            let marker = matches!(shape.geom_type, crate::game_logic::HostGeometryType::Sphere)
                && shape.major_radius == 1.;
            if o.is_kind_of(KindOf::Structure) || (shape.authored && !marker) {
                return None;
            }
            use generals_sim::material::{Mobility, scenery_mobility};
            let (material, size) = o.get_template().physical_class();
            return match scenery_mobility(material, size) {
                // The unified physical description enters contact resolution
                // here: the same canonical profile that crash impacts and
                // blasts read, never a per-interaction rebuild.
                Some(Mobility::Loose) => Some(Self::Loose(o.physical_profile(surface, frame))),
                Some(_) => Some(Self::FixedStone(o.physics_collide_circle_radius().min(6.))),
                None => None,
            };
        }
        Some(match GroundRole::active(o)? {
            GroundRole::Walker => Self::Walker(super::contact_policy::walker_radius(o)),
            GroundRole::Vehicle => Self::Chassis,
        })
    }
}

// Coincident spawns have no contact normal. Always choosing X packs
// an entire squad into a line, especially if that line runs into a wall.
// Spread pairs across the plane without drawing from simulation RNG.
fn coincident_axis(a: ObjectId, b: ObjectId) -> Vec3 {
    let key = a.0.min(b.0).wrapping_mul(0x9e37_79b9) ^ a.0.max(b.0).wrapping_mul(0x85eb_ca6b);
    let axis = match key >> 30 {
        0 => Vec3::X,
        1 => Vec3::Z,
        2 => -Vec3::X,
        _ => -Vec3::Z,
    };
    if a.0 < b.0 { axis } else { -axis }
}

// Canonical order settles ties between identical aligned boxes.
fn separation(a: &Object, b: &Object, delta: Vec3) -> Vec3 {
    if a.id.0 > b.id.0 {
        return -separation(b, a, -delta);
    }
    let push = Hull::of(a).separation(Hull::of(b), delta);
    // Identical boxes have no preferred side. A fixed normal cancels
    // on every interior member of a symmetric neighbourhood.
    if delta.length_squared() < 1e-6 { coincident_axis(a.id, b.id) * push.length() } else { push }
}

fn air_separation(a: &Object, b: &Object, delta: Vec3) -> Vec3 {
    let (left, left_half) = a.contact_vertical_span();
    let (right, right_half) = b.contact_vertical_span();
    let dy = right.y - left.y;
    let overlap = left_half + right_half - dy.abs();
    if overlap <= 0. {
        return Vec3::ZERO;
    }
    let lateral = separation(a, b, delta);
    // Coplanar formations part sideways. Only separate vertically when
    // already stacked, so a level pass never drives one aircraft down.
    if dy.abs() > 0.05 && overlap < lateral.length() {
        Vec3::Y * overlap.copysign(dy)
    } else {
        lateral
    }
}

/// One frozen attachment pass. Only vehicles and structures need a pose.
/// A rejected infantry or prop ID takes one small lookup entry.
struct AttachmentCache<'a> {
    world: &'a GameLogic,
    by_id: game_engine::common::fast_hash::FxHashMap<u32, Option<usize>>,
    peers: Vec<AttachmentPeer<'a>>,
}

impl<'a> AttachmentCache<'a> {
    fn new(world: &'a GameLogic) -> Self {
        Self { world, by_id: Default::default(), peers: Vec::new() }
    }

    fn get(&mut self, id: u32) -> Option<&AttachmentPeer<'a>> {
        let index = (*self.by_id.entry(id).or_insert_with(|| {
            let peer = AttachmentPeer::read(self.world, id)?;
            let index = self.peers.len();
            self.peers.push(peer);
            Some(index)
        }))?;
        Some(&self.peers[index])
    }
}

struct AttachmentPeer<'a> {
    object: &'a Object,
    shape: TrafficShape,
    reach: Vec3,
    fixed: bool,
    yields: bool,
}

impl<'a> AttachmentPeer<'a> {
    fn read(world: &'a GameLogic, id: u32) -> Option<Self> {
        let object = world.objects.get(&ObjectId(id))?;
        let fixed = object.is_kind_of(KindOf::Structure);
        if !fixed && GroundRole::of(object) != Some(GroundRole::Vehicle) {
            return None;
        }
        let hull = Hull::of(object);
        let shape = if fixed { TrafficShape::obstacle(hull) } else { TrafficShape::new(hull, object) };
        let yields = !fixed && matches!(
            Body::of(object, world.timing.frame, world.battle.environment.ground_surface.as_ref()), Some(Body::Chassis)
        );
        Some(Self { object, shape, reach: shape.spacing_extent(shape.extent()), fixed, yields })
    }

    fn in_reach(&self, at: Vec3, reach: Vec3) -> bool {
        let delta = (self.object.get_position() - at).abs();
        // Friendly spacing is planar even for chassis on uneven ground.
        delta.x <= reach.x + self.reach.x && delta.z <= reach.z + self.reach.z
    }
}

impl WorldContacts {
    // Limit the pair before dividing by mass so loaded transports yield less.
    // Position stabilization never integrates thrust or applies a second impulse.
    fn split(&mut self, a: &Object, b: &Object, push: Vec3, limit: f32) {
        let push = push.clamp_length_max(limit);
        let share = generals_sim::material::mobile_yield_share(a.physics_get_mass(), b.physics_get_mass());
        self.add(a, -push * share, limit);
        self.add(b, push * (1. - share), limit);
    }

    fn add(&mut self, o: &Object, push: Vec3, limit: f32) {
        if !push.is_finite() || push == Vec3::ZERO {
            return;
        }
        self.separated = true;
        let change = self.changes
            .entry(o.id.0)
            .or_insert_with(|| Correction {
                actor: o.display.visual_draw_identity_token.clone(),
                start: o.get_position(),
                push: Vec3::ZERO,
                impulse_step: Vec3::ZERO,
                yielded: 0.,
                limit,
                rolling: false,
            });
        // A parked neighbour and a passing column can request different
        // limits. Respect the tighter one regardless of partition order.
        change.limit = change.limit.min(limit);
        change.push += push;
    }

    // Returns true only when this replaces an immobile bounce. Pedestrians
    // still dispatch their normal AI collision callbacks.
    pub(super) fn receive(&mut self, world: &GameLogic, a: &Object, b: &Object) -> bool {
        self.separated = false;
        // Classic keeps only the original PhysicsBehavior collide response.
        // No scenery/scenery response exists here. Avoid constructing two
        // profiles and sampling terrain for dormant pairs in dense forests.
        if !world.rules.motion_rules.enhanced()
            || (a.is_kind_of(KindOf::Immobile) && b.is_kind_of(KindOf::Immobile))
            || !pair_allowed(a, b)
        {
            return false;
        }
        let surface = world.battle.environment.ground_surface.as_ref();
        let Some(left) = Body::of(a, world.timing.frame, surface) else {
            return false;
        };
        let Some(right) = Body::of(b, world.timing.frame, surface) else {
            return false;
        };
        if !matches!(left, Body::Flying) && !matches!(right, Body::Flying)
            && a.motion.pathfind_layer != b.motion.pathfind_layer
        {
            return false;
        }
        // Orient asymmetric pairs once. Partition order must never decide
        // whether a stone moves or which actor yields.
        use Body::*;
        let (a, b, left, right) = match (&left, &right) {
            (Loose(_) | FixedStone(_), Walker(_) | Chassis)
            | (Walker(_) | Chassis, Flying)
            | (Chassis, Walker(_)) => (b, a, right, left),
            _ => (a, b, left, right),
        };
        let delta = (b.get_position() - a.get_position()).with_y(0.);
        // The parked member has already arrived. Repeated half-corrections
        // from a passing column would carry it hundreds of units away.
        // Still dispatch collision callbacks, and separate two stationary
        // neighbours normally if a previous force pushed them together.
        if matches!(left, Chassis) && matches!(right, Chassis)
            && (a.ai_state() == AIState::Idle) != (b.ai_state() == AIState::Idle)
            && a.owner_player_id.is_some() && a.owner_player_id == b.owner_player_id
            && separate_traffic(world, a, b)
        {
            let push = separation(a, b, delta);
            if a.ai_state() == AIState::Idle {
                self.add(b, push, 0.65);
            } else {
                self.add(a, -push, 0.65);
            }
            return false;
        }
        match (left, right) {
            (Flying, Flying) => {
                self.split(a, b, air_separation(a, b, delta), 1.6);
            }
            // A low pass may touch a ground body. Leave traction with the
            // ground controller and never move the flying body down into it.
            (Flying, Walker(_) | Chassis) => {
                let push = -air_separation(a, b, delta);
                self.add(a, push.with_y(push.y.max(0.)), 0.8);
            }
            // The normal dispatcher owns run-over contacts. A simultaneous
            // passive push would move the victim out of that interaction.
            (Walker(_) | Chassis, Chassis) if !separate_traffic(world, a, b) => {}
            (Chassis, Chassis) if a.motion.collision.allow_collide_force && b.motion.collision.allow_collide_force => {
                let rolling = a.ai_state() == AIState::Moving && b.ai_state() == AIState::Moving;
                self.split(a, b, separation(a, b, delta), if rolling { MARCH_LIMIT } else { 0.8 });
            }
            (Walker(r), Walker(s)) => {
                let overlap = r + s - delta.length();
                if overlap > 0. {
                    let axis = delta.try_normalize().unwrap_or_else(|| coincident_axis(a.id, b.id));
                    self.add(a, -axis * (0.5 * overlap), 0.8);
                    self.add(b, axis * (0.5 * overlap), 0.8);
                }
            }
            (Walker(r), Chassis) => {
                let stride = b.physical_velocity().with_y(0.) * generals_sim::time::LOGIC_FRAME_TIMESTEP;
                let push = Hull::of(b).push_disc(-delta, r);
                let step = step_off_bumper(push, -delta, stride);
                let limit = (stride.length_squared() + (step - push).length_squared()).sqrt().clamp(0.8, 4.);
                self.add(a, step, limit);
            }
            (Walker(r), FixedStone(s)) => {
                self.add(
                    a,
                    -delta.try_normalize().unwrap_or(Vec3::X) * (r + s - delta.length()).max(0.),
                    0.8,
                );
            }
            (Chassis, FixedStone(r)) => {
                self.add(a, -Hull::of(a).push_disc(delta, r), 0.8);
            }
            (Walker(_) | Chassis, Loose(stone)) => {
                let mover = a.physical_profile(surface, world.timing.frame);
                use generals_sim::time::LOGIC_FRAME_TIMESTEP as DT;
                let normal = if delta == Vec3::ZERO {
                    (Vec3::from(mover.velocity) - Vec3::from(stone.velocity)).with_y(0.)
                } else {
                    Hull::of(a).disc_contact(delta).0
                };
                let (reaction, transfer) = mover.couple(&stone, normal);
                if transfer != Vec3::ZERO {
                    self.add(b, transfer * DT, 2.);
                    self.add(a, reaction * DT, 0.8);
                    if let Some(change) = self.changes.get_mut(&a.id.0) {
                        change.impulse_step += reaction * DT;
                        change.yielded += mover.yield_share(&stone);
                    }
                }
                return true;
            }
            _ => {}
        }
        false
    }

    // Turrets can change pose or acquire their measured mesh while both
    // chassis are parked. The ordinary partition only reports body contacts.
    // Include fixed guns in the search radius even when they cannot yield.
    pub(super) fn resolve_attachments(&mut self, world: &mut GameLogic) {
        if !world.rules.motion_rules.enhanced() {
            return;
        }
        let surface = world.battle.environment.ground_surface.as_ref();
        let movable = |o: &Object| matches!(Body::of(o, world.timing.frame, surface), Some(Body::Chassis));
        let mut max_reach = 0.0_f32;
        let mut active = Vec::new();
        for (_, a) in world.objects.candidates(GameLogic::GUN_CONTACT) {
            if !TrafficShape::has_gun(a) || GroundRole::of(a) != Some(GroundRole::Vehicle) {
                continue;
            }
            for gun in a.turrets.turret_runtime.gun.into_iter().chain(a.turrets.alt_turret_runtime.as_ref().and_then(|rt| rt.gun)) {
                max_reach = max_reach.max(gun.sweep_radius());
            }
            if movable(a) {
                active.push(a);
            }
        }
        world.work.frame_scratch.max_gun_reach = max_reach;
        let world: &GameLogic = world;
        let margin = world.partition_manager.sweep_cell_margin()
            .max(max_reach.max(TrafficShape::EXTRA_REACH) + GUN_OWNER_DRIFT);
        let mut patches = crate::game_logic::partition_manager::ContactPatches::new(world.timing.frame);
        let mut nearby = Vec::new();
        let mut correction_cells = WalkerCells::default();
        let mut peers = AttachmentCache::new(world);
        for a in active {
            let shape = TrafficShape::new(Hull::of(a), a);
            let extent = shape.extent();
            let reach = shape.spacing_extent(extent);
            let radius = extent + Vec3::splat(margin);
            let pos = a.get_position();
            let partition = &world.partition_manager;
            let [x0,z0,x1,z1] = partition.cell_box_for_xz(pos - radius, pos + radius);
            let small = x1.saturating_sub(x0) < 16 && z1.saturating_sub(z0) < 16;
            let patched = small && world.objects.registered_len() >= 256;
            let mut check = |id| {
                if id == a.id.0 {
                    return;
                }
                // Keep the original ordered ID sample from each patch.
                // A distant artillery piece can enlarge the query, but
                // cannot enlarge a pair of nearby tanks' contact bounds.
                let Some(body) = peers.get(id) else { return };
                if !body.in_reach(pos, reach) {
                    return;
                }
                let (b, fixed, yields) = (body.object, body.fixed, body.yields);
                if (yields && id < a.id.0 && TrafficShape::has_gun(b))
                    || !super::contact_policy::solid_pair(a, b, world.timing.frame)
                    || (!fixed && !separate_traffic(world, a, b))
                {
                    return;
                }
                let peer = body.shape;
                let push = shape.attachment_push(peer);
                if push == Vec3::ZERO {
                    // Friends ease apart, parked or jammed, until each has
                    // room to turn. Never pushes harder than a slow crawl.
                    if yields && a.owner_player_id == b.owner_player_id && a.owner_player_id.is_some() {
                        let ease = shape.elbow_push(peer).clamp_length_max(ELBOW);
                        let share = generals_sim::material::mobile_yield_share(a.physics_get_mass(), b.physics_get_mass());
                        self.add(a, -ease * share, 0.8);
                        self.add(b, ease * (1. - share), 0.8);
                    }
                    return;
                }
                if yields {
                    self.split_attachment(world, a, b, push, &mut correction_cells);
                } else {
                    self.add(a, -push, 0.8);
                }
            };
            // A gun can span several cells. Share the hull contact budget
            // in crowded patches and keep the original ID order for ties.
            if patched {
                nearby.clear();
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        let Some(rows) = partition.cell_slice(x,z) else { continue };
                        patches.visit((x,z), rows, a.id.0,
                            |id| world.traffic_class(world.objects.get(&ObjectId(id))?),
                            |slice| nearby.extend(slice.iter().map(|row| row.id)));
                    }
                }
                nearby.sort_unstable();
                nearby.dedup();
                for &id in &nearby { check(id); }
            } else {
                partition.visit_distinct_sweep_candidates(pos - radius, pos + radius, check);
            }
        }
    }

    // Keep the mass split whenever possible. Only probe the escape routes
    // after a real penetration, and transfer blocked travel to the free side.
    fn split_attachment(&mut self, world: &GameLogic, a: &Object, b: &Object, push: Vec3, cells: &mut WalkerCells) {
        const LIMIT: f32 = 0.8;
        let distance = push.length().min(LIMIT);
        let axis = push.normalize();
        let mut available = |o: &Object, direction: Vec3| {
            let end = world.correction_endpoint(o, direction * distance, false, cells);
            (end - o.get_position()).dot(direction).clamp(0., distance)
        };
        let share = generals_sim::material::mobile_yield_share(a.physics_get_mass(), b.physics_get_mass());
        let left = available(a, -axis);
        let right = available(b, axis);
        if left < 0.01 && right < 0.01 {
            self.pinned.push((a.id, b.id));
            return;
        }
        let travel = (distance * share).max(distance - right).min(left);
        self.add(a, -axis * travel, LIMIT);
        self.add(b, axis * (distance - travel).min(right), LIMIT);
    }

    pub(super) fn separated_last_pair(&self) -> bool {
        self.separated
    }

    pub(super) fn commit(
        self,
        world: &mut GameLogic,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let mut cells = WalkerCells::default();
        for (id, change) in self.changes {
            world.apply_contact_correction(ObjectId(id), change, effects, &mut cells);
        }
        // Recheck after all translations. A tank in a jam may have several
        // neighbors, but it cannot spend its turn rate once per contact.
        let mut turned = std::collections::BTreeSet::new();
        for (a, b) in self.pinned {
            for (id, peer) in [(a, b), (b, a)] {
                if !turned.contains(&id.0) && world.turn_pinned_barrel(id, peer) {
                    turned.insert(id.0);
                    break;
                }
            }
        }
    }
}

impl GameLogic {
    /// Avoid dirtying the entire awake roster at the end of every partition
    /// pass. Only a real overlap needs a visibility or carrier lookup.
    pub(super) fn finish_contact_frame(&mut self) {
        let updates: Vec<_> = self.objects.awake().filter_map(|(&id, o)| {
            let contact = &o.motion.collision.collision_interaction;
            let overlap = contact.current_overlap.is_some() || contact.previous_overlap.is_some();
            let advance = overlap && self.advances_overlap(o);
            (advance || o.motion.physics_motion.landing_splat_done).then_some((id, advance))
        }).collect();
        for (id, advance) in updates {
            let Some(o) = self.objects.get_mut(&id) else { continue };
            if advance {
                o.advance_physics_overlap_frame();
            }
            o.motion.physics_motion.clear_frame_landing_splat();
        }
    }

    fn advances_overlap(&self, o: &Object) -> bool {
        let wreck = o.status.destroyed || !o.is_alive();
        let stunned = o.motion.shock.stun_frames > 0 || o.motion.collision.landing_bounce.audio_pending > 0;
        if !wreck && o.is_kind_of(KindOf::Immobile) && !stunned {
            return false;
        }
        let mobile = o.can_move();
        if !wreck && !mobile && stunned {
            return true;
        }
        let moving_wreck = wreck && (o.movement.velocity.length_squared() > 1e-6
            || o.get_position().y > o.motion.surface.ground_height
            || o.motion.physics_motion.allow_to_fall
            || o.motion.shock.stun_frames > 0);
        (mobile || moving_wreck)
            && !o.display.appearance.drawable_hidden
            && !o.abilities.interactions.hijacker.in_vehicle
            && !o.transit.contained_by.and_then(|id| self.objects.lookup(&id))
                .is_some_and(|carrier| carrier.is_enclosing_container_for(o))
    }

    // Only a moving, supported loose body needs slope samples. Sleeping
    // scenery stays out of the active motion list until another impact.
    pub(super) fn rolling_body(o: &Object, frame: u32) -> bool {
        o.motion.loose.is_none()
            && (o.is_kind_of(KindOf::Immobile) || o.is_kind_of(KindOf::Hulk))
            && o.movement.velocity.y.abs() < 0.001
            && o.movement.velocity.with_y(0.).length_squared() > 1e-6
            && o.motion.physics.pending_velocity_change.length_squared() <= 1e-6
            && !o.motion.physics_motion.allow_to_fall && !o.motion.physics_motion.pending_ground_collide
            && matches!(Body::of(o, frame, None), Some(Body::Loose(_)))
    }

    pub(super) fn roll_supported_body(
        &mut self, id: ObjectId, effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use generals_sim::time::LOGIC_FRAME_TIMESTEP as DT;
        let Some(o) = self.objects.get(&id) else {
            return;
        };
        let start = o.get_position();
        let actor = o.display.visual_draw_identity_token.clone();
        let on_deck = o.motion.pathfind_layer != PathfindLayerEnum::Ground as u8;
        let height = |p| {
            if on_deck {
                self.pathfinding_system.grid.layer_height_clipped(p, o.motion.pathfind_layer, f32::NEG_INFINITY)
            } else {
                self.raw_terrain_ground_height_at(p)
            }
        };
        let slope = |axis: Vec3| {
            let diff = height(start + axis) - height(start - axis);
            if diff.is_finite() { 0.5 * diff } else { 0. }
        };
        let mut gradient = Vec3::new(slope(Vec3::X), 0., slope(Vec3::Z));
        let surface = &self.battle.environment.landscape.ground;
        if !on_deck && !surface.is_empty() {
            use generals_sim::environment::landscape::SPAN;
            use glam::Vec3Swizzles;
            // A centered grade avoids a vertical collision at a cell edge.
            let grade = |d: glam::Vec2| {
                (surface.sample(start.xz() + d * SPAN).relief
                    - surface.sample(start.xz() - d * SPAN).relief)
                    / (2. * SPAN)
            };
            gradient += Vec3::new(grade(glam::Vec2::X), 0., grade(glam::Vec2::Y));
        }
        let gravity = o.gravity_per_second_squared().abs();
        let patch = crate::game_logic::ground_surface::ContactSurface::at(
            self.battle.environment.ground_surface.as_ref(), surface, start, on_deck,
        );
        let drag = patch.drag(o.body_material());
        // Gravity tangent to the supporting plane, with rolling resistance
        // proportional to normal load. Friction cannot reverse a resting body.
        let load = gravity / (1. + gradient.length_squared());
        let velocity = o.movement.velocity.with_y(0.) - gradient * (load * DT);
        let speed = (velocity.length() - load * 0.22 * drag * DT).max(0.);
        let push = velocity.normalize_or_zero() * (speed * DT);
        // Stop by default on a rejected sweep or a drop outside support.
        let Some(o) = self.objects.get_mut(&id) else {
            return;
        };
        o.set_physical_velocity(Vec3::ZERO);
        self.apply_contact_correction(id, Correction { actor, start, push, impulse_step: Vec3::ZERO, yielded: 0., limit: 2., rolling: true }, effects, &mut WalkerCells::default());
    }

    // Scenery has no roof support. A falling body brushing its side
    // must retain tangential velocity even on repeated partition contacts.
    pub(super) fn resolve_falling_scenery_contact(&mut self, id: ObjectId, obstacle: ObjectId) -> bool {
        if !self.rules.motion_rules.enhanced() {
            return false;
        }
        let (Some(body), Some(prop)) = (self.objects.get(&id), self.objects.get(&obstacle)) else {
            return false;
        };
        if body.motion.loose.is_some() {
            // The rigid motion sweep already handled walls. Running the
            // structure spring again at every overlapping pose would kick
            // resting debris and clear only the host's velocity mirror.
            if prop.is_kind_of(KindOf::Structure) {
                return true;
            }
        } else if body.is_alive() || !body.is_above_terrain() || prop.is_kind_of(KindOf::Structure) {
            return false;
        }
        let delta = (body.get_position() - prop.get_position()).with_y(0.);
        let push = Hull::of(prop).separation(Hull::of(body), delta);
        if let Some(normal) = push.try_normalize() {
            let velocity = body.physical_velocity();
            let inward = -velocity.dot(normal);
            if inward > 0.
                && let Some(body) = self.objects.get_mut(&id)
            {
                let along = velocity + normal * inward;
                body.set_physical_velocity(along);
                let force = inward * body.physics_structure_stiffness() * body.physics_get_mass();
                body.apply_physics_force(normal * force, self.timing.frame);
            }
        }
        true
    }

    // Use the same wall sweep and receiving terrain for all passive corrections.
    // Publish the real pose so the partition, model, and shadow move together.
    fn correction_endpoint(&self, o: &Object, correction: Vec3, flying: bool, cells: &mut WalkerCells) -> Vec3 {
        let p = o.get_position();
        let end = self.sweep_correction(o, p + correction, cells).end;
        if !flying && o.motion.pathfind_layer == PathfindLayerEnum::Ground as u8 {
            let grid = &self.pathfinding_system.grid;
            if let Some((stop, _)) = grid.ground_contact(o, p, end) {
                return stop;
            }
            if !grid.is_valid_pos(grid.world_to_grid(end)) {
                return p;
            }
        }
        end
    }

    fn apply_contact_correction(
        &mut self,
        id: ObjectId,
        change: Correction,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        cells: &mut WalkerCells,
    ) {
        let p = change.start;
        let mut correction = change.push.clamp_length_max(change.limit);
        let Some(o) = self.objects.get_mut(&id) else {
            return;
        };
        if !std::sync::Arc::ptr_eq(&change.actor, &o.display.visual_draw_identity_token)
            || o.get_position() != p
        {
            return;
        }
        let Some(body) = Body::of(
            o,
            self.timing.frame,
            self.battle.environment.ground_surface.as_ref(),
        ) else {
            return;
        };
        // A small recoil or a wall behind the driver can prevent translation,
        // but the velocity exchange still happened. Normalize multiple hits by
        // their total yield so a pile of stationary stones cannot reverse a car.
        if change.impulse_step != Vec3::ZERO && matches!(body, Body::Walker(_) | Body::Chassis) {
            let step = (change.impulse_step / change.yielded.max(1.)).clamp_length_max(change.limit);
            o.add_velocity(step / generals_sim::time::LOGIC_FRAME_TIMESTEP);
        }
        if correction.length_squared() < 0.0001 {
            return;
        }
        let Some(o) = self.objects.get(&id) else {
            return;
        };
        // A pilot who already flew this tick may redirect the step or
        // yield distance. A second forward push would add free speed.
        // Stationary overlaps still need passive separation.
        if matches!(body, Body::Flying) && o.motion.locomotor.horizontal_stepped_frame == Some(self.timing.frame) {
            let leg = o.movement.velocity.with_y(0.) * generals_sim::time::LOGIC_FRAME_TIMESTEP;
            if leg.length_squared() > 0.0001 {
                let redirected = (leg + correction.with_y(0.)).clamp_length_max(leg.length());
                correction = (redirected - leg).with_y(correction.y);
            }
        }
        // Two moving ranks can each push back harder than a whole
        // stride. Deflect excess braking to the driver's passing side
        // instead of repeatedly undoing the same forward step. Keep the
        // total displacement cap and sweep it against walls and enemies.
        if change.limit == MARCH_LIMIT && matches!(body, Body::Chassis) && o.ai_state() == AIState::Moving
            && let Some(forward) = o.movement.velocity.with_y(0.).try_normalize()
        {
            let speed = o.movement.velocity.with_y(0.).length();
            let braking = -correction.dot(forward);
            let excess = braking - (0.5 * speed * generals_sim::time::LOGIC_FRAME_TIMESTEP).max(0.35);
            if excess > 0. {
                let side = Vec3::new(-forward.z, 0., forward.x);
                let hand = if correction.dot(side) < -0.08 { -1. } else { 1. };
                correction = (correction + excess * (forward + side * hand)).clamp_length_max(change.limit);
            }
        }
        let grid = &self.pathfinding_system.grid;
        let mut to = self.correction_endpoint(o, correction, matches!(body, Body::Flying), cells);
        let ground = if matches!(body, Body::Flying) {
            if !grid.is_valid_pos(grid.world_to_grid(to))
                || !self.can_divert(o)
            {
                return;
            }
            let terrain = super::flight_terrain::FlightTerrainView {
                grid,
                logical: Some(self.services.world_services.terrain().as_ref()),
                terrain: self.battle.terrain.as_ref(),
            };
            let surface = terrain.surface_at(to, o.motion.surface.ground_height);
            let (_, height) = terrain.support_below(to.with_y(p.y), surface, false);
            let floor = self.physics_ground_y_with_deck(o, height);
            if to.y <= floor + 0.05 {
                return;
            }
            floor
        } else {
            let on_ground = o.motion.pathfind_layer == PathfindLayerEnum::Ground as u8;
            let cell = grid.world_to_grid(to);
            if (to - p).length_squared() < 0.0001
                || !grid.is_valid_pos(cell)
                || (o.motion.locomotor.locomotor_surfaces != 0
                    && !valid_movement_terrain_at(grid, o.motion.locomotor.locomotor_surfaces, to, o.motion.pathfind_layer))
            {
                return;
            }
            let ground = if on_ground {
                if grid.cell_type(cell) == generals_sim::pathfinding::PathfindCellType::Impassable {
                    return;
                }
                self.raw_terrain_ground_height_at(to)
            } else {
                // Use the same live support as a falling body. A navigation
                // stamp alone cannot authorize a push off a retired deck.
                if grid.layer_cell_type(o.motion.pathfind_layer, cell)
                    != Some(generals_sim::pathfinding::PathfindCellType::Clear)
                {
                    return;
                }
                let (layer, height) = self.layer_below(to.with_y(p.y + 1.), 0., true);
                if layer != o.motion.pathfind_layer {
                    return;
                }
                height
            };
            if (ground - p.y).abs() > 1.0 {
                return;
            }
            to.y = ground;
            ground
        };
        if self.set_owned_object_position_with_effects(id, to, self.timing.frame, effects)
            && let Some(o) = self.objects.get_mut(&id)
            && std::sync::Arc::ptr_eq(&change.actor, &o.display.visual_draw_identity_token)
            && o.get_position() == to
        {
            o.set_ground_height_residual(ground, true);
            if let Body::Walker(radius) = body {
                self.logistics.field_operations.fieldcraft.room.note_displacement(o, radius, self.timing.frame);
            }
            if matches!(body, Body::Loose(_)) {
                // Carry only accepted travel. Contact adds to existing motion,
                // while an inertial step replaces it after the collision sweep.
                let step = (to - p).with_y(0.);
                let dt = generals_sim::time::LOGIC_FRAME_TIMESTEP;
                if let Some(rigid) = o.motion.loose.as_mut() {
                    // A rigid wreck integrates its own velocity on the next
                    // tick. Writing only the host mirror loses the shove.
                    rigid.push(step / dt, Vec3::ZERO);
                    o.publish_loose_velocity();
                    return;
                }
                let previous = if change.rolling { Vec3::ZERO } else { o.movement.velocity.with_y(0.) };
                o.set_physical_velocity((previous + step / dt).clamp_length_max(change.limit / dt));
                if o.loose_remnant() {
                    return;
                }
                let turn = step.length() / o.geometry_info().major_radius.max(1.);
                let axis = Vec3::Y.cross(step).normalize_or_zero();
                if axis != Vec3::ZERO {
                    let pose = o.get_transform_matrix();
                    let mut rolled = glam::Mat4::from_axis_angle(axis, turn) * pose;
                    rolled.w_axis = pose.w_axis;
                    o.set_transform_matrix_with_partition_owner(rolled, self.timing.frame, effects, &mut self.partition_manager);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walker_slips_off_a_moving_bumper_without_losing_separation() {
        for forward in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
            let side = Vec3::new(-forward.z, 0., forward.x);
            let nose = forward * 12.;
            for shoulder in [side, -side] {
                let push = step_off_bumper(2. * forward, nose + shoulder, forward);
                assert_eq!(push, 2. * forward + shoulder);
                assert_eq!(step_off_bumper(shoulder, nose, forward), shoulder);
            }
            assert_eq!(step_off_bumper(forward, nose, Vec3::ZERO), forward);
            assert_eq!(step_off_bumper(forward, nose, -forward), forward);
            assert_eq!(step_off_bumper(Vec3::ZERO, nose, forward), Vec3::ZERO);
        }
    }

    #[test]
    fn mixed_parking_and_march_limits_are_independent_of_neighbor_order() {
        let hull = Object::new(ThingTemplate::new("Vehicle"), ObjectId(1), Team::USA);
        for caps in [[0.65, MARCH_LIMIT], [MARCH_LIMIT, 0.65]] {
            let mut contacts = WorldContacts::default();
            for cap in caps { contacts.add(&hull, Vec3::X, cap); }
            let change = &contacts.changes[&hull.id.0];
            assert_eq!(change.limit, 0.65);
            assert_eq!(change.push, 2. * Vec3::X);
        }
    }

    #[test]
    fn retired_contact_cannot_push_a_replacement_at_the_same_position() {
        let mut world = GameLogic::new();
        let id = ObjectId(71);
        let mut effects = Default::default();
        // An earlier actor callback may have retired this ID before the sweep.
        world.roll_supported_body(id, &mut effects);

        let mut vehicle = ThingTemplate::new("ContactVehicle");
        vehicle.add_kind_of(KindOf::Vehicle).set_health(100.);
        let original = Object::new(vehicle.clone(), id, Team::USA);
        let mut contacts = WorldContacts::default();
        contacts.add(&original, Vec3::X, 1.);
        let mut pending = contacts.changes.remove(&id.0).unwrap();
        pending.impulse_step = Vec3::X;
        let replacement = Object::new(vehicle, id, Team::USA);
        let position = replacement.get_position();
        let velocity = replacement.physical_velocity();
        world.objects.insert(id, replacement);
        world.apply_contact_correction(id, pending, &mut effects, &mut WalkerCells::default());
        assert_eq!(world.objects[&id].get_position(), position);
        assert_eq!(world.objects[&id].physical_velocity(), velocity);
    }

    #[test]
    fn attachment_cache_keeps_only_live_peer_shapes_for_the_current_pass() {
        let mut world = GameLogic::new();
        let mut vehicle = ThingTemplate::new("Vehicle");
        vehicle.add_kind_of(KindOf::Vehicle).set_health(100.);
        let id = ObjectId(257);
        world.objects.insert(id, Object::new(vehicle, id, Team::USA));
        let mut cache = AttachmentCache::new(&world);
        for key in 1..=256 {
            assert_eq!(cache.get(id.0).unwrap().object.id, id);
            assert!(cache.get(key).is_none());
        }
        assert_eq!(cache.peers.len(), 1);
        drop(cache);
        let next = Vec3::new(420., 0., 100.);
        world.objects.get_mut(&id).unwrap().set_position(next);
        assert_eq!(AttachmentCache::new(&world).get(id.0).unwrap().object.get_position(), next);
    }

    #[test]
    fn attachment_bounds_retain_rotated_clearance_and_long_barrels() {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("TestTank");
        template.add_kind_of(KindOf::Vehicle).set_health(100.);
        template.geometry.geometry_info.authored = true;
        template.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
        template.geometry.geometry_info.major_radius = 10.;
        template.geometry.geometry_info.minor_radius = 6.;
        template.geometry.geometry_info.height = 6.;
        for id in [ObjectId(1), ObjectId(2)] {
            let mut tank = Object::new(template.clone(), id, Team::USA);
            tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
            tank.turrets.turret_ai.turret_enabled = true;
            tank.set_orientation(0.);
            tank.set_position(Vec3::ZERO);
            world.objects.insert(id, tank);
        }
        let mut contacts = [0; 3];
        for yaw in [0_f32, 15., 45., 90., 180.] {
            for x in 1..90 {
                let tank = world.objects.get_mut(&ObjectId(2)).unwrap();
                tank.set_orientation(yaw.to_radians());
                tank.set_position(Vec3::new(x as f32, 0., 2.));
                tank.turrets.turret_runtime.gun = Some(crate::assets::models::Barrel {
                    art_angles: (0., 0.), pitches: false,
                    pivot: Vec3::new(0., 0., 3.), hinge: Vec3::new(0., 0., 3.),
                    center: Vec3::new(25., 0., 3.), half: Vec3::new(25., 1., 1.),
                });
                let a = AttachmentPeer::read(&world, 1).unwrap();
                let b = AttachmentPeer::read(&world, 2).unwrap();
                let close = b.in_reach(a.object.get_position(), a.reach);
                let hits = a.shape.attachment_push(b.shape) != Vec3::ZERO;
                let spacing = a.shape.elbow_push(b.shape) != Vec3::ZERO;
                assert!(close || (!hits && !spacing));
                contacts[0] += usize::from(hits && x > 35);
                contacts[1] += usize::from(spacing && !hits);
                contacts[2] += usize::from(!close);
            }
        }
        assert!(contacts.into_iter().all(|n| n > 0), "{contacts:?}");
    }

    #[test]
    fn infantry_traffic_coincident_pairs_spread_in_two_dimensions() {
        let a = ObjectId(1);
        let mut spread = Vec3::ZERO;
        for id in 2..12 {
            let b = ObjectId(id);
            let axis = coincident_axis(a, b);
            assert_eq!(axis, -coincident_axis(b, a));
            spread += axis.abs();
        }
        assert!(spread.x > 0. && spread.z > 0.);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires retail Zero Hour content via GENERALS_RETAIL_CONTENT_ROOT"]
    fn retail_shell_uses_size_for_decorative_stone_contacts() {
        use crate::match_host::RetailWorldDefinitions;
        let definitions = RetailWorldDefinitions::load_for_verification().expect("retail definitions");
        let mut world = definitions.boot_skirmish_world().expect("retail world");
        world.with_own_services_mut(|world| {
            world.start_new_game(GameMode::Shell).expect("start shell");
            assert!(world.load_map("Maps/ShellMapMD/ShellMapMD.map"));
        });
        for _ in 0..90 {
            world.with_own_services_mut(GameLogic::update);
        }
        let mut seen = [false; 2];
        for (_, o) in world.host_objects().registered() {
            let small = match o.get_template().name.as_str() {
                "RockClusterSmall01" => true,
                "RockClusterMedium01" => false,
                _ => continue,
            };
            let response = Body::of(o, world.timing.frame, world.battle.environment.ground_surface.as_ref());
            if (o.get_position().y - o.motion.surface.ground_height).abs() > 0.05 {
                assert!(response.is_none(), "unsupported scenery must stay out of ground contacts");
                continue;
            }
            assert!(
                matches!(
                    (small, response),
                    (true, Some(Body::Loose(_))) | (false, Some(Body::FixedStone(_)))
                ),
                "stone {:?} {:?} immobile={} structure={} active={} layer={} invalid={} held={} destroyed={}",
                o.id, o.geometry_info(), o.is_kind_of(KindOf::Immobile), o.is_kind_of(KindOf::Structure),
                collidable(o, world.timing.frame), o.motion.pathfind_layer, o.motion.navigation.allow_invalid_position, o.is_physics_held(), o.status.destroyed,
            );
            seen[usize::from(small)] = true;
        }
        assert_eq!(seen, [true; 2]);
    }

    #[test]
    fn loose_stones_follow_the_contact_face_in_either_order() {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(200., 200., 10.);
        let p = Vec3::new(50., 0., 50.);
        let mut car = Object::new(ThingTemplate::new("Car"), ObjectId(1), Team::USA);
        car.set_position(p);
        car.set_orientation(0.);
        car.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
        // Heavy enough that the mass coupling stays within a percent of the
        // full closing transfer this test was written for.
        car.motion.physics.physics_mass = 1000.;
        let mut shape = *car.geometry_info();
        shape.authored = true;
        shape.geom_type = crate::game_logic::HostGeometryType::Box;
        shape.major_radius = 8.;
        shape.minor_radius = 3.;
        car.set_geometry_shape(shape);
        let start = p + Vec3::new(5., 0., 3.5);
        let id = ObjectId(2);
        let mut template = ThingTemplate::new("RockClusterSmall01");
        template.add_kind_of(KindOf::Immobile);
        template.geometry.geometry_info.authored = true;
        template.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
        template.geometry.geometry_info.major_radius = 1.;
        for reverse in [false, true] {
            let mut stone = Object::new(template.clone(), id, Team::USA);
            stone.set_position(start);
            world.objects.insert(id, stone);
            for (side, expected) in [(0., 0.), (-30., 0.), (15., 0.5)] {
                car.movement.velocity = Vec3::new(30., 0., side);
                let stone = &world.objects[&id];
                let (a, b) = if reverse { (stone, &car) } else { (&car, stone) };
                assert!(super::super::collide_dispatch::host_geom_collides(a, b).is_some());
                let mut contacts = WorldContacts::default();
                assert!(contacts.receive(&world, a, b));
                contacts.commit(&mut world, &mut Default::default());
                let displacement = world.objects[&id].get_position() - start;
                assert!(
                    (displacement - Vec3::Z * expected).length() < 0.01,
                    "side {side}: {displacement:?} vs {expected}"
                );
            }
        }
    }

    fn loose_stone_fixture(mass: f32) -> (GameLogic, ObjectId, ObjectId, Vec3) {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(200., 200., 10.);
        let p = Vec3::new(50., 0., 50.);
        let car_id = ObjectId(1);
        let mut car = Object::new(ThingTemplate::new("Car"), car_id, Team::USA);
        car.set_position(p);
        car.set_orientation(0.);
        car.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
        car.motion.physics.physics_mass = mass;
        car.movement.velocity = Vec3::new(30., 0., 15.);
        let mut shape = *car.geometry_info();
        shape.authored = true;
        shape.geom_type = crate::game_logic::HostGeometryType::Box;
        shape.major_radius = 8.;
        shape.minor_radius = 3.;
        car.set_geometry_shape(shape);
        world.objects.insert(car_id, car);
        let start = p + Vec3::new(5., 0., 3.5);
        let stone_id = ObjectId(2);
        let mut template = ThingTemplate::new("RockClusterSmall01");
        template.add_kind_of(KindOf::Immobile);
        template.geometry.geometry_info.authored = true;
        template.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
        template.geometry.geometry_info.major_radius = 1.;
        let mut stone = Object::new(template, stone_id, Team::USA);
        stone.set_position(start);
        world.objects.insert(stone_id, stone);
        (world, car_id, stone_id, start)
    }

    #[test]
    fn a_rolling_body_accelerates_downhill_and_turns_about_its_center() {
        let (mut world, _, stone, start) = loose_stone_fixture(8.);
        let mut map = game_engine::map_data::MapData::new();
        map.width = 32;
        map.height = 32;
        map.heightmap = (0..1024).map(|i| ((i % 32) * 6) as u8).collect();
        map.boundaries = vec![glam::IVec2::new(32, 32)];
        world.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap();
        let start = start.with_y(world.raw_terrain_ground_height_at(start));
        place(&mut world, stone, start);
        let o = world.objects.get_mut(&stone).unwrap();
        o.set_ground_height_residual(start.y, true);
        o.movement.velocity = -Vec3::X * 3.;
        let before = o.get_transform_matrix();
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.integrate_owned_physics_motion_with_effects(&mut Default::default()).unwrap();
        let o = &world.objects[&stone];
        assert!(o.movement.velocity.x < -3.);
        assert!(o.get_position().y < start.y);
        assert_ne!(before.y_axis, o.get_transform_matrix().y_axis);
        assert_eq!(o.get_transform_matrix().w_axis.truncate(), o.get_position());
    }

    #[test]
    fn a_grounded_hulk_slides_without_tumbling_or_restarting_after_flattening() {
        let (mut w, car, id, at) = loose_stone_fixture(8.);
        let mut t = ThingTemplate::new("Hulk");
        t.add_kind_of(KindOf::Hulk).add_kind_of(KindOf::Immobile);
        let mut hull = Object::new(t, id, Team::USA);
        hull.set_position(at);
        let pose = hull.get_transform_matrix();
        w.objects.insert(id, hull);
        let mut contacts = WorldContacts::default();
        assert!(contacts.receive(&w, &w.objects[&car], &w.objects[&id]));
        contacts.commit(&mut w, &mut Default::default());
        assert!(GameLogic::rolling_body(&w.objects[&id], w.timing.frame));
        w.roll_supported_body(id, &mut Default::default());
        assert!(w.objects[&id].get_position().z > at.z);
        assert_eq!(w.objects[&id].get_transform_matrix().y_axis, pose.y_axis);
        super::super::contact_policy::flatten_wreck(w.objects.get_mut(&id).unwrap());
        assert!(!GameLogic::rolling_body(&w.objects[&id], w.timing.frame));
    }

    #[test]
    fn a_wreck_on_a_bridge_meets_only_traffic_on_its_deck() {
        let (mut w, car, id, at) = loose_stone_fixture(40.);
        w.pathfinding_system.grid.stamp_bridge_deck(
            Vec3::new(20., 12., 20.), Vec3::new(80., 12., 20.),
            Vec3::new(20., 12., 80.), Vec3::new(80., 12., 80.),
            false, &crate::game_logic::pathfinding::PathfindingGround::Flat(0.),
        );
        let (layer, height) = w.layer_below(at.with_y(13.), 0., true);
        assert_eq!(height, 12.);
        assert_ne!(layer, PathfindLayerEnum::Ground as u8);
        let mut t = ThingTemplate::new("Hulk");
        t.add_kind_of(KindOf::Hulk).add_kind_of(KindOf::Immobile);
        let mut wreck = Object::new(t, id, Team::USA);
        wreck.set_position(at.with_y(height));
        wreck.motion.pathfind_layer = layer;
        wreck.set_ground_height_residual(height, true);
        w.objects.insert(id, wreck);
        let mut contacts = WorldContacts::default();
        assert!(!contacts.receive(&w, &w.objects[&car], &w.objects[&id]));
        let driver = w.objects.get_mut(&car).unwrap();
        driver.set_position(driver.get_position().with_y(height));
        driver.motion.pathfind_layer = layer;
        driver.set_ground_height_residual(height, true);
        assert!(contacts.receive(&w, &w.objects[&car], &w.objects[&id]));
        contacts.commit(&mut w, &mut Default::default());
        let moved = w.objects[&id].get_position();
        assert!(moved.z > at.z);
        w.roll_supported_body(id, &mut Default::default());
        let final_pos = w.objects[&id].get_position();
        assert!(final_pos.z > moved.z);
        assert_eq!(final_pos.y, height);
    }

    #[test]
    fn a_sleeping_rigid_wreck_keeps_the_impulse_and_only_has_one_integrator() {
        let (mut w, car, id, at) = loose_stone_fixture(40.);
        let mut t = ThingTemplate::new("Hulk");
        t.add_kind_of(KindOf::Hulk).add_kind_of(KindOf::Immobile);
        let mut hull = Object::new(t, id, Team::USA);
        hull.set_position(at);
        hull.motion.physics.physics_mass = 10.;
        hull.set_loose(Vec3::ONE).rest();
        assert!(!hull.needs_loose_step());
        w.objects.insert(id, hull);
        let mut contacts = WorldContacts::default();
        assert!(contacts.receive(&w, &w.objects[&car], &w.objects[&id]));
        contacts.commit(&mut w, &mut Default::default());
        let hull = &w.objects[&id];
        let driver = &w.objects[&car];
        assert!(hull.needs_loose_step());
        assert!(!GameLogic::rolling_body(hull, w.timing.frame));
        let v = hull.physical_velocity();
        assert!((v.z - 12.).abs() < 0.001, "{v:?}");
        assert!((driver.movement.velocity.z - 12.).abs() < 0.001);
        assert_eq!(driver.movement.velocity.x, 30.);
        assert_eq!(hull.physical_profile(None, w.timing.frame).velocity, v.to_array());
        let after = hull.get_position();
        w.integrate_owned_physics_motion_with_effects(&mut Default::default()).unwrap();
        assert!(w.objects[&id].get_position().z > after.z);
    }

    #[test]
    fn tiny_recoil_changes_speed_and_a_rolling_stone_can_push_a_parked_car() {
        for (mass, driver_speed, prop_speed) in [(1000., 15., 0.), (10., 0., -12.)] {
            let (mut w, car, id, _) = loose_stone_fixture(mass);
            w.objects.get_mut(&car).unwrap().movement.velocity.z = driver_speed;
            w.objects.get_mut(&id).unwrap().movement.velocity.z = prop_speed;
            let prop_mass = w.objects[&id].physical_profile(None, w.timing.frame).mass;
            let expected = (mass * driver_speed + prop_mass * prop_speed) / (mass + prop_mass);
            let mut contacts = WorldContacts::default();
            assert!(contacts.receive(&w, &w.objects[&car], &w.objects[&id]));
            contacts.commit(&mut w, &mut Default::default());
            let driver = w.objects[&car].movement.velocity;
            assert!((driver.z - expected).abs() < 0.001, "{driver:?} vs {expected}");
            assert_eq!(driver.x, 30.);
        }
    }

    #[test]
    fn loose_contact_coasts_then_sleeps_without_another_push() {
        let (mut world, car, stone, start) = loose_stone_fixture(8.);
        let mut contacts = WorldContacts::default();
        assert!(contacts.receive(&world, &world.objects[&car], &world.objects[&stone]));
        contacts.commit(&mut world, &mut Default::default());
        let first = world.objects[&stone].get_position();
        assert!(first.z > start.z);
        assert!(GameLogic::rolling_body(&world.objects[&stone], world.timing.frame));
        for _ in 0..120 {
            if !GameLogic::rolling_body(&world.objects[&stone], world.timing.frame) { break; }
            world.roll_supported_body(stone, &mut Default::default());
        }
        let o = &world.objects[&stone];
        assert!(o.get_position().z > first.z);
        assert_eq!(o.movement.velocity, Vec3::ZERO);
        assert_eq!(o.get_position().y, o.motion.surface.ground_height);
    }

    #[test]
    fn walkers_share_the_same_loose_contact_and_do_not_pull_receding_stones() {
        for reverse in [true, false] {
            let (mut world, id, stone, start) = loose_stone_fixture(1.);
            let mut template = ThingTemplate::new("Walker");
            template.add_kind_of(KindOf::Infantry);
            let mut walker = Object::new(template, id, Team::USA);
            walker.set_position(start - Vec3::X);
            walker.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
            walker.movement.velocity = Vec3::X * 15.;
            world.objects.insert(id, walker);
            let mut contacts = WorldContacts::default();
            let (a, b) = if reverse { (stone, id) } else { (id, stone) };
            assert!(contacts.receive(&world, &world.objects[&a], &world.objects[&b]));
            contacts.commit(&mut world, &mut Default::default());
            assert!(world.objects[&stone].get_position().x > start.x);
            world.objects.get_mut(&stone).unwrap().movement.velocity = Vec3::X * 20.;
            let mut contacts = WorldContacts::default();
            contacts.receive(&world, &world.objects[&a], &world.objects[&b]);
            assert!(!contacts.separated_last_pair());
        }
    }

    #[test]
    fn loose_stones_couple_to_chassis_mass_with_conserved_momentum() {
        // The same closing travel moves a small stone almost fully under a
        // heavy hull and barely under a light one; whatever the stone does
        // not take resists the chassis instead. Positional momentum transfer
        // is exactly conserved between the pair.
        let stone_mass = generals_sim::material::scenery_mass(
            generals_sim::material::Material::Stone,
            generals_sim::material::SizeClass::Small,
        );
        let mut outcomes = Vec::new();
        for mass in [50., 5.] {
            let (mut world, car_id, stone_id, start) = loose_stone_fixture(mass);
            {
                let car = &world.objects[&car_id];
                let stone = &world.objects[&stone_id];
                assert!(super::super::collide_dispatch::host_geom_collides(car, stone).is_some());
                let mut contacts = WorldContacts::default();
                assert!(contacts.receive(&world, car, stone));
                contacts.commit(&mut world, &mut Default::default());
            }
            let stone_push = world.objects[&stone_id].get_position() - start;
            let car_push =
                world.objects[&car_id].get_position() - Vec3::new(50., 0., 50.);
            outcomes.push((mass, stone_push, car_push));
        }
        let (_heavy_mass, heavy_stone, heavy_car) = outcomes[0];
        let (_light_mass, light_stone, light_car) = outcomes[1];
        // Ordering: the heavy hull carries the stone further and is resisted less.
        assert!(
            heavy_stone.length() > light_stone.length(),
            "heavy {heavy_stone:?} light {light_stone:?}"
        );
        assert!(
            light_car.length() > heavy_car.length(),
            "heavy {heavy_car:?} light {light_car:?}"
        );
        // Mass ratio and conservation: each hull carries its inelastic share
        // of the 0.5-unit closing travel into the stone, and the momentum the
        // stone gains is the momentum the hull loses.
        for (mass, stone_push, car_push) in outcomes {
            let share = mass / (mass + stone_mass);
            assert!(
                (stone_push.length() - 0.5 * share).abs() < 0.01,
                "mass {mass}: stone {} vs {}",
                stone_push.length(),
                0.5 * share
            );
            let gained = stone_mass * stone_push.length();
            let lost = mass * car_push.length();
            assert!(
                (gained - lost).abs() < 0.02,
                "mass {mass}: gained {gained} lost {lost}"
            );
        }
    }

    #[test]
    fn falling_body_keeps_vertical_and_tangential_speed_along_scenery() {
        let mut world = GameLogic::new();
        let mut prop = ThingTemplate::new("Scenery");
        prop.add_kind_of(KindOf::Immobile);
        prop.geometry.geometry_info.authored = true;
        prop.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
        prop.geometry.geometry_info.major_radius = 4.;
        prop.geometry.geometry_info.minor_radius = 4.;
        prop.geometry.geometry_info.height = 20.;
        let mut wall = Object::new(prop, ObjectId(1), Team::USA);
        wall.set_position(Vec3::new(50., 0., 50.));
        let mut wreck = Object::new(ThingTemplate::new("Wreck"), ObjectId(2), Team::USA);
        wreck.set_position(Vec3::new(54., 5., 51.));
        wreck.active_body_ledger.health.current = 0.;
        wreck.movement.velocity = Vec3::new(-30., -60., 15.);
        world.objects.insert(wall.id, wall);
        world.objects.insert(wreck.id, wreck);
        for _ in 0..2 {
            assert!(world.apply_immobile_collide_bounce(ObjectId(2), ObjectId(1), 5.).unwrap());
            let body = &world.objects[&ObjectId(2)];
            assert_eq!(body.movement.velocity, Vec3::new(0., -60., 15.));
            assert_eq!(body.motion.physics.pending_velocity_change.y, 0.);
        }
        let rebound = world.objects[&ObjectId(2)].motion.physics.pending_velocity_change;
        assert!(rebound.x > 0.);
        let body = world.objects.get_mut(&ObjectId(2)).unwrap();
        body.motion.physics.pending_velocity_change = Vec3::ZERO;
        // The movement mirror is still tangent, but a fresh blast has
        // pushed the rigid hull back into the obstacle.
        body.set_loose(Vec3::ONE).velocity = Vec3::new(-30., -60., 15.);
        for _ in 0..2 {
            assert!(world.apply_immobile_collide_bounce(ObjectId(2), ObjectId(1), 5.).unwrap());
            let body = &world.objects[&ObjectId(2)];
            assert_eq!(body.physical_velocity(), Vec3::new(0., -60., 15.));
            assert_eq!(body.movement.velocity, Vec3::new(0., -60., 15.));
            assert_eq!(body.motion.physics.pending_velocity_change, rebound);
        }
    }

    fn place(w: &mut GameLogic, id: ObjectId, pos: Vec3) {
        let (o, partition) = w.host_object_and_partition_mut(id).unwrap();
        o.set_position_with_partition_owner(pos, 0, &mut Default::default(), partition);
    }

    fn pair() -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        world.add_player(Player::new(0, Team::USA, "Pilot", true));
        {
            let mut grid = world.services.world_services.shroud().lock().unwrap();
            grid.init_shroud_grid_at_origin_with_cell_size([0., 0.], 400., 400., 40.)
                .unwrap();
            world.partition_manager.configure_grid_from_shroud(&grid);
        }
        let mut spawn = |name: &str, appearance, x| {
            let mut t = ThingTemplate::new(name);
            t.add_kind_of(KindOf::Aircraft);
            t.geometry.geometry_info.authored = true;
            t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Cylinder;
            t.geometry.geometry_info.major_radius = 6.;
            t.geometry.geometry_info.height = 5.;
            world.definitions.templates.insert(t.name.clone(), t);
            let id = world
                .create_object_for_player(name, 0, Vec3::new(x, 60., 100.))
                .unwrap();
            let o = world.objects.get_mut(&id).unwrap();
            o.motion.locomotor.loco_appearance = appearance;
            o.motion.collision.allow_collide_force = true;
            o.motion.physics.physics_mass = 1.;
            o.motion.surface.ground_height = 0.;
            id
        };
        let jet = spawn("WingProbe", LocomotorAppearance::Wings, 100.);
        let heli = spawn("HoverProbe", LocomotorAppearance::Hover, 102.);
        (world, jet, heli)
    }

    #[test]
    fn corrections_follow_only_the_live_floor_and_never_snap_to_soil() {
        let (mut w, _, _) = pair();
        let grid = &mut w.pathfinding_system.grid;
        let [a, b, c, d] = [
            Vec3::new(40., 20., 60.), Vec3::new(40., 20., 140.),
            Vec3::new(160., 20., 60.), Vec3::new(160., 20., 140.),
        ];
        let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.);
        grid.stamp_bridge_deck(a, b, c, d, false, &ground);
        grid.admit_flight_bridge_order(&[[a, b, d, c]]);
        let layer = grid.first_bridge_layer_id().unwrap();
        let mut t = ThingTemplate::new("DeckWalker");
        t.add_kind_of(KindOf::Infantry);
        w.definitions.templates.insert(t.name.clone(), t);
        let at = Vec3::new(100., 20., 100.);
        let mut walker = |offset: f32| {
            let id = w.create_object_for_player("DeckWalker", 0, at + Vec3::X * offset).unwrap();
            place(&mut w, id, at + Vec3::X * offset);
            let o = w.objects.get_mut(&id).unwrap();
            o.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
            o.motion.pathfind_layer = layer;
            o.motion.surface.ground_height = at.y;
            id
        };
        let left = walker(0.);
        let right = walker(1.);
        let mut contacts = WorldContacts::default();
        w.objects.get_mut(&right).unwrap().motion.pathfind_layer = PathfindLayerEnum::Ground as u8;
        contacts.receive(&w, &w.objects[&left], &w.objects[&right]);
        assert!(contacts.changes.is_empty());
        w.objects.get_mut(&right).unwrap().motion.pathfind_layer = layer;
        contacts.receive(&w, &w.objects[&left], &w.objects[&right]);
        contacts.commit(&mut w, &mut Default::default());
        let settled = w.objects[&left].get_position();
        assert!(settled.x < at.x && settled.y == at.y, "{settled:?}");
        let mut retry = WorldContacts::default();
        retry.add(&w.objects[&left], -Vec3::X, 0.8);
        w.pathfinding_system.grid.stamp_bridge_deck(a, b, c, d, true, &ground);
        retry.commit(&mut w, &mut Default::default());
        assert_eq!(w.objects[&left].get_position(), settled);
    }

    #[test]
    fn controlled_flight_rejects_a_queued_diversion() {
        let (mut world, id, _) = pair();
        let start = world.objects[&id].get_position();
        let mut pending = WorldContacts::default();
        pending.add(&world.objects[&id], Vec3::X, 1.);
        world.objects.get_mut(&id).unwrap().aircraft.jet_ai.taxi_to_takeoff = true;
        assert!(!world.can_divert(&world.objects[&id]));
        pending.commit(&mut world, &mut Default::default());
        assert_eq!(world.objects[&id].get_position(), start);
    }

    #[test]
    fn partition_separates_level_flight_by_loaded_mass_without_changing_altitude() {
        let (mut w, a, b) = pair();
        w.objects.get_mut(&b).unwrap().motion.physics.contained_items_mass = 2.;
        let start = [a, b].map(|id| w.objects[&id].get_position());
        w.update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        let [da, db] = [a, b].map(|id| w.objects[&id].get_position());
        assert!(
            da.x < start[0].x && db.x > start[1].x,
            "{start:?} -> {da:?} {db:?}"
        );
        assert!(((start[0].x - da.x) - 3. * (db.x - start[1].x)).abs() < 0.001);
        assert_eq!([da.y, db.y], [start[0].y, start[1].y]);
    }

    #[test]
    fn classic_rules_leave_overlaps_to_the_original_collide_response() {
        let (mut w, a, b) = pair();
        let mut contacts = WorldContacts::default();
        contacts.receive(&w, &w.objects[&a], &w.objects[&b]);
        assert!(contacts.separated_last_pair() && !contacts.changes.is_empty());
        w.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
        let mut classic = WorldContacts::default();
        assert!(!classic.receive(&w, &w.objects[&a], &w.objects[&b]));
        assert!(!classic.separated_last_pair() && classic.changes.is_empty());
        let start = [a, b].map(|id| w.objects[&id].get_position());
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        assert_eq!([a, b].map(|id| w.objects[&id].get_position()), start);
    }

    #[test]
    fn flight_separation_respects_vertical_clearance_and_exclusions() {
        let (mut w, a, b) = pair();
        let mut contacts = WorldContacts::default();
        let pos = w.objects[&a].get_position();
        place(&mut w, b, pos + Vec3::Y * 6.);
        contacts.receive(&w, &w.objects[&a], &w.objects[&b]);
        assert!(contacts.changes.is_empty());
        place(&mut w, b, pos + Vec3::Y * 4.);
        contacts.receive(&w, &w.objects[&a], &w.objects[&b]);
        assert_eq!(contacts.changes[&a.0].push, -Vec3::Y * 0.5);
        assert_eq!(contacts.changes[&b.0].push, Vec3::Y * 0.5);
        let mut ignored = WorldContacts::default();
        w.objects.get_mut(&a).unwrap().status.no_collisions = true;
        ignored.receive(&w, &w.objects[&a], &w.objects[&b]);
        assert!(ignored.changes.is_empty());
    }

    #[test]
    fn low_pass_clears_a_motorcycle_without_lifting_the_rider_or_overriding_landing() {
        let (mut w, a, _) = pair();
        let mut t = ThingTemplate::new("BikeProbe");
        t.add_kind_of(KindOf::Vehicle);
        let mut bike = Object::new(t, ObjectId(9999), Team::USA);
        bike.motion.locomotor.loco_appearance = LocomotorAppearance::Motorcycle;
        let mut g = *bike.geometry_info();
        g.authored = true;
        g.geom_type = crate::game_logic::HostGeometryType::Cylinder;
        g.major_radius = 3.;
        g.height = 4.;
        bike.set_geometry_shape(g);
        let pos = Vec3::new(100., 0., 100.);
        bike.set_position(pos);
        place(&mut w, a, pos + Vec3::Y * 3.5);
        let plane = &w.objects[&a];
        let mut contacts = WorldContacts::default();
        contacts.receive(&w, &bike, plane);
        assert_eq!(contacts.changes.len(), 1);
        assert_eq!(contacts.changes[&a.0].push, Vec3::Y * 0.5);
        w.objects.get_mut(&a).unwrap().aircraft.jet_ai.landing_in_progress = true;
        contacts.commit(&mut w, &mut Default::default());
        assert_eq!(w.objects[&a].get_position().y, 3.5);
    }
}
