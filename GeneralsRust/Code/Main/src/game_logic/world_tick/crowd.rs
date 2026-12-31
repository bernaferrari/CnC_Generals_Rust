//! Ground traffic for a single simulation tick.
//!
//! Survey the world once, plan from that frozen snapshot, then commit
//! movement and requests to yield in object order. Long-lived reservations
//! and return trips belong to the world's formation state in `elbow_room`.
mod bins;
mod ranks;
mod steering;
mod yielding;

use super::super::*;
use super::contact_policy::{GroundRole, collidable, walker_radius};
use crate::game_logic::elbow_room::reserved_leg;
use game_engine::common::fast_hash::FxHashMap;
use generals_game_domain::math::PortableMath as _;
use glam::{Vec2, Vec3Swizzles};
use std::collections::BTreeMap;

const CELL: f32 = 40.;

/// Directions tried, to either side of the wanted one.
const FAN: [f32; 8] = [0., 0.18, 0.38, 0.62, 0.92, 1.25, 1.65, 2.1];

const LANES: usize = 2 * FAN.len() - 1;

/// Portable trig is identical for every mover, regardless of heading. Build
/// the fan once per survey, then rotate it just once per traveller.
fn steering_fan() -> [(f32, f32, f32); LANES] {
    std::array::from_fn(|i| {
        let turn = FAN[i.div_ceil(2)] * if i % 2 == 1 { 1. } else { -1. };
        (turn.p_cos(), turn.p_sin(), turn)
    })
}

/// A walker has one steering disc. A chassis has one at each end.
#[derive(Clone, Copy)]
pub(super) struct Body {
    pub(super) id: ObjectId,
    pub(super) at: Vec2,
    axis: Vec2,
    /// World units per second in the XZ plane.
    pub(super) velocity: Vec2,
    speed: f32,
    course: Vec2,
    /// Offset of each steering disc from the center along the forward axis.
    pub(super) disc_offset: f32,
    pub(super) radius: f32,
    pub(super) layer: u8,
    pub(super) owner: Option<u32>,
    pub(super) is_walker: bool,
    pub(super) moving: bool,
    /// Stands idle and may be asked to step aside.
    may_yield: bool,
}

#[derive(Default)]
pub(super) struct Crowd {
    fan: [(f32, f32, f32); LANES],
    pub(super) bodies: Vec<Body>,
    cells: bins::Bins,
    pub(super) places: FxHashMap<ObjectId, u32>,
    widest: f32,
    infantry: ranks::InfantryFlow,
    /// Sorted by the unit asked to yield. The first requester has priority.
    requests: BTreeMap<ObjectId, yielding::YieldRequest>,
    /// Units close enough to stop without a final pivot.
    stop_at_post: Vec<ObjectId>,
    /// Remaining clearance for each unit in a single-file queue.
    pub(super) queue: FxHashMap<ObjectId, f32>,
    /// Waiting positions for the opposing column.
    pub(super) bays: FxHashMap<ObjectId, Vec2>,
    /// Temporary guidance into the open lane.
    pub(super) leads: FxHashMap<ObjectId, Vec2>,
    pub(super) channels: FxHashMap<ObjectId, crate::game_logic::elbow_room::Gap>,
    /// Predictions indexed by the same body order as the spatial index.
    plans: Vec<Option<steering::PreparedPlan>>,
}

#[derive(Debug)]
pub(super) struct Course {
    pub(super) heading: Vec3,
    pub(super) speed_limit: f32,
}

fn cell(p: Vec2) -> (i32, i32) {
    let c = (p / CELL).floor();
    (c.x as i32, c.y as i32)
}

fn can_yield(unit: &Object) -> bool {
    unit.ai_state() == AIState::Idle
        && unit.can_move()
        && !unit.is_disabled()
        && !unit.status.using_ability
}

impl Body {
    fn rear_allowance(&self) -> f32 {
        0.3 * self.disc_offset
    }

    /// Friendly infantry have time to clear a vehicle's lane.
    fn has_friendly_walker(&self, peer: &Body) -> bool {
        !self.is_walker && peer.is_walker && peer.owner == self.owner
    }

    fn from_object(world: &GameLogic, o: &Object) -> Option<Self> {
        // A prize on the ground is walked around like a wreck.
        let prize = world.logistics.field_operations.air_drops.lies_there(o.id);
        let wreck = prize || o.is_kind_of(KindOf::Hulk);
        let role = GroundRole::of(o).or(wreck.then_some(GroundRole::Vehicle))?;
        if !prize && !collidable(o, world.timing.frame) || o.status.destroyed || (!wreck && !o.is_alive())
        {
            return None;
        }
        let is_walker = role == GroundRole::Walker;
        let shape = o.geometry_info();
        let radius = if is_walker {
            walker_radius(o)
        } else {
            shape.minor_radius.min(shape.major_radius).max(2.)
        };
        let radius = if prize {
            crate::game_logic::air_drops::PRIZE_ROOM
        } else {
            radius
        };
        let disc_offset = if is_walker || prize {
            0.
        } else {
            (shape.major_radius.max(shape.minor_radius) - radius).max(0.)
        };
        let velocity = o.physical_velocity().xz();
        let sent = matches!(o.ai_state(), AIState::Moving | AIState::AttackMoving)
            || crate::game_logic::elbow_room::hauling(o)
            || (o.motion.movement_yield.is_moving_away() && o.movement.target_position.is_some());

        let speed = velocity.length();
        let axis = o.unit_direction_vector_2d();
        Some(Self {
            id: o.id,
            at: o.get_position().xz(),
            axis,
            velocity,
            disc_offset,
            radius,
            speed,
            course: if speed > 1. { velocity / speed } else { axis },
            layer: o.motion.pathfind_layer,
            owner: o.owner_player_id,
            is_walker,
            moving: !wreck && (sent || velocity.length_squared() > 4.),
            may_yield: !wreck && !sent && can_yield(o),
        })
    }
}

impl Crowd {
    pub(super) fn survey(world: &GameLogic) -> Self {
        let mut crowd = Self {
            fan: steering_fan(),
            ..Self::default()
        };
        let mut has_walkers = false;
        for (_, o) in world.objects.registered() {
            let Some(body) = Body::from_object(world, o) else {
                continue;
            };
            let index = crowd.bodies.len() as u32;
            has_walkers |= body.is_walker;
            crowd.widest = crowd.widest.max(body.disc_offset + body.radius);
            crowd.places.insert(body.id, index);
            crowd.bodies.push(body);
        }
        crowd.cells = bins::Bins::build(&crowd.bodies);
        if has_walkers {
            crowd.infantry = ranks::InfantryFlow::survey(&crowd.bodies);
        }
        crowd
    }

    fn body(&self, id: ObjectId) -> Option<&Body> {
        self.bodies.get(*self.places.get(&id)? as usize)
    }

    fn guided(&self, id: ObjectId) -> bool {
        self.queue.contains_key(&id) || self.bays.contains_key(&id) || self.leads.contains_key(&id)
    }

    /// The final walk can use normal steering past friendly infantry.
    /// Nobody can claim an occupied post or cut through a vehicle or wreck.
    pub(super) fn open_walker_approach(&self, unit: &Object, post: Vec2) -> bool {
        let at = unit.get_position().xz();
        let step = post - at;
        let radius = walker_radius(unit);
        let reach = 0.5 * step.length() + self.widest + radius;
        self.occupants(at.lerp(post, 0.5), reach).all(|(_, body)| {
            if body.id == unit.id || body.layer != unit.motion.pathfind_layer {
                return true;
            }
            let closest =
                if body.is_walker && body.owner.is_some() && body.owner == unit.owner_player_id {
                    post
                } else {
                    let t = (body.at - at).dot(step) / step.length_squared().max(f32::EPSILON);
                    at + t.clamp(0., 1.) * step
                };
            body.at.distance_squared(closest) >= (body.radius + body.disc_offset + radius).powi(2)
        })
    }

    /// Inspect every body in the overlapping cells before granting a post
    /// or a passage. A late arrival can be the only occupant of the lane.
    pub(super) fn occupants(&self, at: Vec2, reach: f32) -> impl Iterator<Item = (usize, &Body)> {
        bins::cells(cell(at - reach), cell(at + reach))
            .flat_map(|key| self.cells.get(key))
            .map(|&i| (i as usize, &self.bodies[i as usize]))
    }

    /// Bounded steering sample for estimates such as a parked row's width.
    fn near(&self, at: Vec2, reach: f32) -> impl Iterator<Item = &Body> {
        let (lo, hi) = (cell(at - reach), cell(at + reach));
        self.cells.nearby(lo, hi, 0).map(|i| &self.bodies[i])
    }

    pub(super) fn rank_near(&self, me: &Body, reach: f32) -> impl Iterator<Item = (usize, &Body)> {
        let (lo, hi) = (cell(me.at - reach), cell(me.at + reach));
        self.cells
            .nearby(lo, hi, me.id.0 as usize)
            .map(|i| (i, &self.bodies[i]))
    }
}

impl Object {
    pub(super) fn travels_with(&self, other: &Object) -> bool {
        self.owner_player_id == other.owner_player_id
            && GroundRole::active(self).is_some()
            && GroundRole::active(other).is_some()
    }
}

impl GameLogic {
    pub(super) fn fellow_travellers(&self, a: ObjectId, b: ObjectId) -> bool {
        let (Some(a), Some(b)) = (self.objects.get(&a), self.objects.get(&b)) else {
            return false;
        };
        a.travels_with(b)
    }

    /// Skip clear routing bends so units don't all queue for the same spot.
    /// A waypoint chosen by the player still has to be reached.
    pub(super) fn cut_corners(&mut self, ids: &[ObjectId]) {
        for id in ids {
            let Some(target) = self.objects.get(id).and_then(|o| self.shortcut(o)) else {
                continue;
            };
            let Some(o) = self.objects.get_mut(id) else {
                continue;
            };
            o.movement.path_cursor.advance(&o.movement.path);
            o.refresh_follow_path_extra_distance();
            o.movement.target_position = Some(target);
        }
    }

    fn shortcut(&self, o: &Object) -> Option<Vec3> {
        if !o.movement.has_next_path_node()
            || GroundRole::active(o).is_none()
            || o.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
        {
            return None;
        }
        // A retry may have deliberately routed around parked armor.
        // Preserve its bends until the unit is moving freely again.
        if reserved_leg(o)
            || self.logistics.field_operations.fieldcraft.room.awaiting_route(o)
            || self.logistics.field_operations.fieldcraft.room.stalled(o.id, self.timing.frame)
        {
            return None;
        }
        let is_walker = o.is_kind_of(KindOf::Infantry);
        let at = o.get_position();
        let m = &o.movement;
        let current = m.path.node(m.path_cursor.current()?)?;
        let next = m.path.node(current.next_optimized?)?;
        let node = current.position;
        let distance_sq = node.xz().distance_squared(at.xz());
        let reach = if is_walker { 40. } else { 60. };
        if distance_sq > reach * reach {
            return None;
        }
        let grid = &self.pathfinding_system.grid;
        let cell_sq = grid.grid_size().powi(2);
        // The pathfinder can leave a cell center just before the exact
        // click. Skipping that center projects the mover past the short
        // return leg, losing the waypoint as well.
        let before_waypoint = !next.can_optimize
            && next.next_optimized.is_some()
            && node.xz().distance_squared(next.position.xz()) <= cell_sq;
        if distance_sq > cell_sq
            && (!current.can_optimize || before_waypoint)
        {
            return None;
        }
        // Bends on and before a bridge lead onto it.
        if m.path
            .nodes()
            .iter()
            .any(|n| n.layer.is_some_and(|l| l != o.motion.pathfind_layer))
        {
            return None;
        }
        let next = next.position;
        // Whoever is still in the yard of his factory leaves by the door.
        if grid.is_static_blocked(grid.world_to_grid(at)) {
            return None;
        }
        if !grid.ground_leg_clear(at, next, o.ground_surfaces(), o.motion.collision.crusher_level > 0) {
            return None;
        }
        // Never immediately undo a route around a burning road.
        if grid.has_hazards()
            && grid.segment_risk(at, next, is_walker)
                > grid.segment_risk(at, node, is_walker) + grid.segment_risk(node, next, is_walker)
        {
            return None;
        }
        if !is_walker {
            let shape = o.geometry_info();
            let way = (next - at).xz().try_normalize()?;
            let radii = Vec2::new(shape.major_radius, shape.minor_radius);
            // A shortcut has to be enterable before the chassis turns.
            // Testing only the future heading can discard the one bend
            // keeping the nose clear of a wall.
            let heading = Vec3::new(way.x, 0., way.y);
            if grid
                .steering_contact(at, next, way, radii, o.motion.collision.crusher_level > 0)
                .is_some()
                || !grid.can_enter_heading(o, heading, next.xz().distance(at.xz()))
            {
                return None;
            }
        }
        Some(next.with_y(at.y))
    }
}

#[test]
fn occupied_post_after_a_full_steering_window_stays_blocked() {
    let mut template = ThingTemplate::new("ReturningWalker");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    let mut walker = Object::new(template, ObjectId(1), Team::USA);
    walker.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    walker.set_position(Vec3::new(8., 0., 12.));
    let post = Vec2::new(24., 12.);
    let mut peer = Body::from_object(&GameLogic::new(), &walker).unwrap();
    peer.at = Vec2::splat(36.);
    let mut crowd = Crowd {
        widest: peer.radius,
        ..Crowd::default()
    };
    for id in 2..=65 {
        crowd.bodies.push(Body {
            id: ObjectId(id),
            ..peer
        });
    }
    crowd.cells = bins::Bins::build(&crowd.bodies);
    assert!(crowd.open_walker_approach(&walker, post));
    crowd.bodies.push(Body {
        id: ObjectId(66),
        at: post,
        ..peer
    });
    for _ in 0..2 {
        crowd.cells = bins::Bins::build(&crowd.bodies);
        assert_eq!(crowd.near(post, 1.).count(), 64);
        assert_eq!(crowd.occupants(post, 1.).count(), 65);
        assert!(!crowd.open_walker_approach(&walker, post));
        crowd.bodies.reverse();
    }
}

#[test]
fn waiting_rank_keeps_its_footprint_but_only_plans_after_rerouting() {
    use generals_sim::object::group_movement::MASS_ORDER;
    for count in [2, MASS_ORDER] {
        check_waiting_formation(count);
    }
}

#[cfg(test)]
fn check_waiting_formation(formation_size: usize) {
    use generals_sim::object::group_movement::MASS_ORDER;
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(800., 800., 10.);
    let mut template = ThingTemplate::new("ReroutedTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let mut posts = Vec::new();
    let waiting = ObjectId(1);
    // Parallel prediction depends on total traffic. Even a two-unit order
    // must ignore a stale route while the rest of the battle is moving.
    for i in 0..MASS_ORDER as u32 {
        let id = ObjectId(i + 1);
        let mut actor = Object::new(template.clone(), id, Team::USA);
        actor.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        let at = Vec3::new(
            100. + (i % 12) as f32 * 32.,
            0.,
            100. + (i / 12) as f32 * 32.,
        );
        actor.set_position(at);
        actor.set_ai_state(
            AIState::Moving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let post = at + Vec3::X * 180.;
        actor.motion.navigation.requested_destination = Some(post);
        actor.movement.target_position = Some(post);
        actor.motion.navigation.waiting_for_path = id == waiting;
        posts.push((id, post.xz()));
        world.objects.insert(id, actor);
    }
    world
        .logistics.field_operations.fieldcraft
        .room
        .assign(posts.into_iter().take(formation_size));
    let mut crowd = Crowd::survey(&world);
    world.look_ahead(&mut crowd);
    let slot = crowd.places[&waiting] as usize;
    assert!(crowd.plans[slot].is_none());
    assert!(crowd.plans[crowd.places[&ObjectId(2)] as usize].is_some());
    assert!(
        crowd
            .near(crowd.bodies[slot].at, 1.)
            .any(|b| b.id == waiting)
    );
    world.objects.get_mut(&waiting).unwrap().motion.navigation.waiting_for_path = false;
    world.look_ahead(&mut crowd);
    assert!(crowd.plans[slot].is_some());
}

#[cfg(test)]
#[test]
fn corner_cutting_keeps_special_routes_banks_and_fire_detours() {
    use generals_sim::pathfinding::PathfindCellType;
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(400., 400., 10.);
    let mut template = ThingTemplate::new("ShortcutWalker");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    let id = ObjectId(1);
    let mut unit = Object::new(template, id, Team::Neutral);
    let start = Vec3::new(105., 0., 105.);
    let bend = start + Vec3::Z * 36.;
    let goal = start + Vec3::X * 70.;
    unit.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    unit.set_position(start);
    unit.movement.set_path_coords(vec![start, bend, goal]);
    unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
    unit.motion.navigation.is_exact_path = true;
    world.objects.insert(id, unit);
    let advance = |world: &mut GameLogic| {
        world.cut_corners(&[id]);
        world.objects[&id].movement.current_path_position()
    };
    assert_eq!(advance(&mut world), Some(bend));
    world.objects.get_mut(&id).unwrap().motion.navigation.is_exact_path = false;
    assert_eq!(
        advance(&mut world),
        Some(bend),
        "keep the explicit waypoint"
    );
    world
        .objects
        .get_mut(&id)
        .unwrap()
        .movement
        .path
        .set_node_can_optimize(1, true);
    let unit = world.objects.get_mut(&id).unwrap();
    unit.set_ai_state(
        AIState::Moving,
        1,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.motion.navigation.requested_destination = Some(start - Vec3::X * 50.);
    unit.motion.navigation.waiting_for_path = true;
    world.share_berths(&[id]);
    assert_eq!(advance(&mut world), Some(bend), "pending redirect");
    world.objects.get_mut(&id).unwrap().motion.navigation.waiting_for_path = false;
    let bank = start + Vec3::X * 30.;
    let cell = world.pathfinding_system.grid.world_to_grid(bank);
    world
        .pathfinding_system
        .grid
        .set_cell_type(cell, PathfindCellType::Water);
    assert_eq!(advance(&mut world), Some(bend));
    world
        .pathfinding_system
        .grid
        .set_cell_type(cell, PathfindCellType::Clear);
    let mut ground = generals_sim::environment::landscape::Ground::default();
    ground.burn(bank.xz(), 2.);
    world.pathfinding_system.grid.refresh_landscape(&mut ground);
    assert_eq!(advance(&mut world), Some(bend));
    world
        .pathfinding_system
        .grid
        .refresh_landscape(&mut Default::default());
    assert_eq!(advance(&mut world), Some(goal));
}
