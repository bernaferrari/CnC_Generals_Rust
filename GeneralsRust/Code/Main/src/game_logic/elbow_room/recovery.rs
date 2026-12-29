//! Detect lost progress and retry a bounded number of ground routes per tick.
use super::*;
use generals_sim::object::group_movement::MASS_ORDER;
use generals_sim::pathfinding::PathfindLayerEnum;

const PROGRESS_DISTANCE: f32 = 5.;
const DOCK_REASSIGNMENT_RADIUS: f32 = 80.;
const POST_APPROACH_RADIUS: f32 = 60.;
const RETRY_DELAY_FRAMES: u32 = 20;
const MAX_DELAY_STEPS: u32 = 8;

/// Distance along the remaining route. Penalize a path that stops short
/// so a truncated route cannot masquerade as progress.
pub(super) fn way_left(o: &Object, bound: Vec2) -> f32 {
    let (mut from, mut left) = (o.get_position().xz(), 0.);
    for (_, node) in o
        .movement
        .path
        .iter_from_raw(o.movement.path_cursor.current())
    {
        left += from.distance(node.position.xz());
        from = node.position.xz();
    }
    left + 4. * from.distance(bound)
}

impl Stall {
    fn observe(o: &Object, previous: &BTreeMap<ObjectId, Self>, now: u32) -> Option<Self> {
        if !(o.is_kind_of(KindOf::Infantry) || o.is_kind_of(KindOf::Vehicle))
            || o.is_kind_of(KindOf::Aircraft)
            || !o.is_alive()
            || o.transit.contained_by.is_some()
            || o.is_disabled()
            || o.motion.navigation.waiting_for_path
            || o.owner_player_id.is_none()
            || scripted_or_tactical_leg(o)
            || o.motion.movement_yield.is_moving_away()
            || o.motion.pathfind_layer != PathfindLayerEnum::Ground as u8
        {
            return None;
        }

        // A collector can approach the same dock from several directions.
        // Other approach paths remain owned by their current controller.
        let same_goal_radius = if hauling(o) {
            DOCK_REASSIGNMENT_RADIUS
        } else if o.ai_state() == AIState::Moving && !o.motion.navigation.is_approach_path {
            0.
        } else {
            return None;
        };

        let bound = o
            .motion.navigation.requested_destination
            .or(o.movement.path.last().copied())?
            .xz();
        let left = way_left(o, bound);
        let mut stall = previous
            .get(&o.id)
            .copied()
            .filter(|s| s.bound.distance(bound) <= same_goal_radius)
            .unwrap_or(Self {
                left,
                route: o.motion.navigation.path_timestamp,
                since: now,
                bound,
                tries: 0,
            });
        stall.bound = bound;
        // Replacing a route changes the distance baseline. Only real
        // progress on that route restarts the patience timer.
        if stall.route != o.motion.navigation.path_timestamp {
            stall.left = left;
            stall.route = o.motion.navigation.path_timestamp;
        } else if left + PROGRESS_DISTANCE < stall.left {
            stall.left = left;
            stall.since = now;
        }
        Some(stall)
    }

    fn patience_frames(&self, room: &ElbowRoom, o: &Object) -> u32 {
        let near_post = o.is_kind_of(KindOf::Infantry)
            && o.get_position().xz().distance_squared(self.bound)
                < POST_APPROACH_RADIUS * POST_APPROACH_RADIUS
            && room.bound_for(o.id, self.bound);
        // Retry a blocked bend sooner than a final approach around armor.
        if room.marching(o) || (near_post && o.movement.has_next_path_node()) {
            30
        } else if near_post {
            60
        } else {
            75
        }
    }

    fn after_retry(self, now: u32) -> Self {
        let delay = RETRY_DELAY_FRAMES * self.tries.min(MAX_DELAY_STEPS);
        Self {
            since: now + delay,
            tries: self.tries + 1,
            ..self
        }
    }

    fn close_enough(&self, room: &ElbowRoom, o: &Object, at: Vec2) -> bool {
        // Failed attempts must never grow the arrival radius.
        let remaining = at.distance(self.bound);
        if !o.is_kind_of(KindOf::Infantry) {
            return remaining < o.geometry_info().major_radius.clamp(5., 11.);
        }
        // The pathfinder can move the end of a walker’s route to a free
        // point beside its post. Require proximity to both positions.
        const TOLERANCE: f32 = 5.;
        remaining < TOLERANCE
            || (room.bound_for(o.id, self.bound)
                && remaining < 2. * TOLERANCE
                && !o.movement.has_next_path_node()
                && o.movement
                    .path
                    .last()
                    .is_some_and(|end| at.distance(end.xz()) < TOLERANCE))
    }
}

impl GameLogic {
    pub(in crate::game_logic) fn think_again(&mut self) {
        let now = self.timing.frame;
        let last = std::mem::take(&mut self.logistics.field_operations.fieldcraft.room.stalls);
        let room = &self.logistics.field_operations.fieldcraft.room;
        let mut stalls = BTreeMap::new();
        let mut stuck = Vec::new();
        for (_, o) in self.objects.awake() {
            let Some(stall) = Stall::observe(o, &last, now) else {
                continue;
            };
            if now >= stall.since + stall.patience_frames(room, o) {
                stuck.push((o.id, stall, o.get_position()));
            }
            stalls.insert(o.id, stall);
        }
        // Older jams get first use of the retry budget. Resolve ties by
        // object identity so registration order never decides priority.
        stuck.sort_unstable_by_key(|(id, stall, _)| (stall.since, id.0));
        let limit = if room.berths.len() >= MASS_ORDER {
            48
        } else {
            12
        };
        for (id, stall, at) in stuck.into_iter().take(limit) {
            let Some(o) = self.objects.get(&id) else {
                continue;
            };
            let to = Vec3::new(stall.bound.x, at.y, stall.bound.y);
            if hauling(o) {
                self.assign_unit_approach_path(id, to);
            } else if stall.close_enough(&self.logistics.field_operations.fieldcraft.room, o, at.xz())
                && self.pathfinding_system.grid.ground_leg_clear(
                    at,
                    to,
                    o.ground_surfaces(),
                    o.motion.collision.crusher_level > 0,
                )
            {
                stalls.remove(&id);
                self.logistics.field_operations.fieldcraft.halt.push(id);
                continue;
            } else {
                self.assign_unit_path(id, to, &[]);
            }
            stalls.insert(id, stall.after_retry(now));
        }
        self.logistics.field_operations.fieldcraft.room.stalls = stalls;
    }
}

#[test]
fn repeated_route_retries_back_off_without_moving_the_post() {
    let mut stall = Stall {
        left: 20.,
        route: 1,
        since: 15,
        bound: Vec2::Y,
        tries: 0,
    };
    for (attempt, delay) in [0, 20, 40, 60, 80, 100, 120, 140, 160, 160]
        .into_iter()
        .enumerate()
    {
        let frame = 200 * (attempt as u32 + 1);
        stall = stall.after_retry(frame);
        assert_eq!(stall.since, frame + delay);
        assert_eq!(stall.bound, Vec2::Y);
    }
}
