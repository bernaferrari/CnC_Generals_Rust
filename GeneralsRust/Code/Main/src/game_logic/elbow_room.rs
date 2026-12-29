//! Formation orders and their saved per-world state under enhanced motion.
//! Parking, berth exchanges and route retries each plan against a snapshot
//! before issuing orders. Their order in the fieldcraft tick is significant.
mod neighbors;
mod parking;
mod recovery;
mod trades;

use super::{AIState, GameLogic, KindOf, Object, ObjectId};
use glam::{Vec2, Vec3, Vec3Swizzles};
use neighbors::NeighborGrid;
use std::collections::BTreeMap;

/// A pending parking move, or its cooldown when the target has cleared.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Shuffle {
    to: Option<Vec2>,
    since: u32,
    tries: u32,
}

/// Last useful progress along a route, in world units and logic frames.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Stall {
    /// Remaining path length with a penalty for an incomplete route.
    left: f32,
    route: u32,
    since: u32,
    bound: Vec2,
    tries: u32,
}

/// Temporary sidestep and the post to reclaim once the lane clears.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Errand {
    post: Vec2,
    pub(super) since: u32,
    back: bool,
    tries: u8,
}

impl Errand {
    pub(super) fn can_step_aside(self, now: u32) -> bool {
        !self.back && now.wrapping_sub(self.since) >= 12
    }
}

/// The post assigned to one member of a group order.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Berth {
    order: u32,
    at: Vec2,
    slow: u8,
    mass: bool,
}

/// A one-lane gap in use: its middle, the way through, half its length, its
/// width, and whose turn it is, going along the axis or against it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Gap {
    pub(super) at: Vec2,
    pub(super) axis: Vec2,
    pub(super) half: f32,
    pub(super) width: f32,
    pub(super) flow: f32,
    pub(super) seen: u32,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ElbowRoom {
    /// Only in a save: how long everybody has been held up, see `Object::standstill`.
    #[serde(default)]
    held_up: Vec<(ObjectId, Vec3, u16)>,
    /// Only in a save: how fast hulls are turning, see `Object::spin`.
    #[serde(default)]
    spins: Vec<(ObjectId, u32, f32)>,
    berths: BTreeMap<ObjectId, Berth>,
    orders: u32,
    shuffles: BTreeMap<ObjectId, Shuffle>,
    stalls: BTreeMap<ObjectId, Stall>,
    errands: BTreeMap<ObjectId, Errand>,
    pub(super) gaps: Vec<Gap>,
    #[serde(default)]
    pub(super) dodges: BTreeMap<ObjectId, super::evasion::Dodge>,
    /// Drivers told to go for a man, and whom.
    #[serde(default)]
    pub(super) rams: BTreeMap<ObjectId, ObjectId>,
    /// Target-first index for the two-driver limit on mass attack orders.
    #[serde(default)]
    pub(super) ram_claims: std::collections::BTreeSet<(ObjectId, ObjectId)>,
    /// Until when somebody of a group waits for those ahead of him to be off.
    #[serde(default)]
    lingers: BTreeMap<ObjectId, u32>,
    /// Builders at work on a site.
    #[serde(default)]
    pub(super) shifts: BTreeMap<ObjectId, super::site_work::Shift>,
}

impl ElbowRoom {
    pub(super) fn lingers(&self, id: ObjectId, now: u32) -> bool {
        !self.lingers.is_empty() && self.lingers.get(&id).is_some_and(|until| now < *until)
    }

    // A return trip, retries and the departure delay all belong to one order.
    fn reset_post_motion(&mut self, id: ObjectId) {
        self.errands.remove(&id);
        self.shuffles.remove(&id);
        self.stalls.remove(&id);
        self.lingers.remove(&id);
    }

    /// An accepted Stop cancels the destination. A normal arrival keeps it.
    pub(super) fn release_post(&mut self, id: ObjectId) {
        self.reset_post_motion(id);
        self.berths.remove(&id);
    }

    /// Assign a new order ID to all posts, including stationary members.
    pub(super) fn assign(&mut self, places: impl ExactSizeIterator<Item = (ObjectId, Vec2)>) {
        self.orders = self.orders.wrapping_add(1);
        let order = self.orders;
        let threshold = generals_sim::object::group_movement::MASS_ORDER;
        let mass = places.len() >= threshold;
        for (id, at) in places {
            self.reset_post_motion(id);
            self.berths.insert(
                id,
                Berth {
                    order,
                    at,
                    slow: 0,
                    mass,
                },
            );
        }
    }

    /// Whether this destination still matches the assigned post.
    pub(super) fn bound_for(&self, id: ObjectId, to: Vec2) -> bool {
        self.berths.get(&id).is_some_and(|b| b.at.distance(to) < 2.)
    }

    pub(super) fn post_ids(&self) -> impl ExactSizeIterator<Item = ObjectId> + '_ {
        self.berths.keys().copied()
    }

    /// Explicit waypoints, tactical legs and temporary sidesteps belong
    /// to their own controllers, even while the old post remains reserved.
    fn marching_post(&self, o: &Object) -> Option<&Berth> {
        let berth = self.berths.get(&o.id)?;
        let goal = o.motion.navigation.requested_destination?;
        (o.ai_state() == AIState::Moving
            && !o.motion.movement_yield.is_moving_away()
            && !o.motion.locomotor.moving_backwards
            && !o.is_kind_of(KindOf::Aircraft)
            && matches!(
                o.motion.locomotor.loco_appearance,
                super::LocomotorAppearance::LegsTwo
                    | super::LocomotorAppearance::Treads
                    | super::LocomotorAppearance::WheelsFour
                    | super::LocomotorAppearance::Motorcycle
            )
            && !reserved_leg(o)
            && berth.at.distance_squared(goal.xz()) < 4.)
            .then_some(berth)
    }

    pub(super) fn on_formation_move(&self, o: &Object) -> bool {
        self.marching_post(o).is_some()
    }

    // The order has changed but the previous path may still be installed.
    // Its last node cannot steer or finish the new order, even for a pair.
    pub(super) fn awaiting_route(&self, o: &Object) -> bool {
        o.motion.navigation.waiting_for_path && self.on_formation_move(o)
    }

    pub(super) fn marching(&self, o: &Object) -> bool {
        self.marching_post(o).is_some_and(|b| b.mass)
    }

    // A halted rank is still part of its formation. Other members must
    // be able to filter past its parked hull on the way to the far side.
    pub(super) fn in_rank(&self, o: &Object) -> bool {
        if o.ai_state() == AIState::Idle {
            return self.berths.get(&o.id).is_some_and(|b| {
                b.mass && b.at.distance_squared(o.get_position().xz()) < 40. * 40.
            });
        }
        self.marching(o)
    }

    /// Sharing a player or a destination does not make two crossing columns
    /// members of the same formation. A later order can also split a column.
    pub(super) fn same_rank(&self, a: &Object, b: &Object) -> bool {
        self.berths
            .get(&a.id)
            .zip(self.berths.get(&b.id))
            .is_some_and(|(first, second)| first.order == second.order)
            && self.in_rank(a)
            && self.in_rank(b)
    }

    /// Steering may attempt a closer pass after 45 frames, or after a retry.
    pub(super) fn stalled(&self, id: ObjectId, now: u32) -> bool {
        self.stalls
            .get(&id)
            .is_some_and(|s| s.tries > 0 || now >= s.since + 45)
    }

    pub(super) fn errand(&self, id: ObjectId) -> Option<Errand> {
        self.errands.get(&id).copied()
    }

    /// Only an assigned parking space constrains courtesy steps. Unposted
    /// bystanders may need to clear the full width of a passing column.
    pub(super) fn yield_post(&self, id: ObjectId, at: Vec2) -> Option<Vec2> {
        self.berths
            .get(&id)
            .map(|b| b.at)
            .filter(|post| post.distance_squared(at) <= 48. * 48.)
    }

    /// A contact can move a stationary soldier without a steering request.
    /// Only the first displacement starts the timer. Further contacts must
    /// not postpone the return indefinitely or move its destination.
    pub(super) fn note_displacement(&mut self, unit: &Object, radius: f32, now: u32) {
        if self.berths.is_empty()
            || unit.ai_state() != AIState::Idle
            || unit.movement.target_position.is_some()
            || self.errands.contains_key(&unit.id)
        {
            return;
        }
        let at = unit.get_position().xz();
        if let Some(post) = self.yield_post(unit.id, at)
            && post.distance_squared(at) > (2. * radius).powi(2)
        {
            self.ask(unit.id, post, now);
        }
    }

    /// Repeated sidesteps preserve the first return destination.
    pub(super) fn ask(&mut self, id: ObjectId, from: Vec2, now: u32) {
        let errand = self.errands.entry(id).or_insert(Errand {
            post: from,
            since: now,
            back: false,
            tries: 0,
        });
        (errand.since, errand.back) = (now, false);
    }
}

/// These legs belong to a combat, scripted, hazard avoidance or approach
/// controller. Steering can request room, but formation shortcuts and
/// retries must not replace the leg with a plain move.
pub(super) fn reserved_leg(o: &Object) -> bool {
    o.motion.navigation.is_approach_path || scripted_or_tactical_leg(o)
}

fn scripted_or_tactical_leg(o: &Object) -> bool {
    o.motion.navigation.is_exact_path
        || o.motion.navigation.is_attack_path
        || o.motion.navigation.is_safe_path
        || o.unit_ai_runtime.linked_waypoint().is_some()
}

/// Driving to or from a dock is a journey like any other.
pub(super) fn hauling(o: &Object) -> bool {
    matches!(
        o.ai_state(),
        AIState::Gathering | AIState::ReturningResources
    ) && o.movement.path_cursor.current().is_some()
}

impl GameLogic {
    /// A group sets off from the front to the back, within a third of a second.
    pub(crate) fn ripple_start(&mut self, group: &[ObjectId]) {
        let now = self.timing.frame;
        self.logistics.field_operations.fieldcraft.room.lingers.retain(|_, until| now < *until);
        if group.len() < 4 || !self.rules.motion_rules.enhanced() {
            return;
        }
        let mut ways: Vec<(f32, ObjectId)> = group
            .iter()
            .filter_map(|id| {
                let o = self.objects.get(id)?;
                // Deferred requests can still have an empty or superseded path.
                let to = if self.logistics.field_operations.fieldcraft.experiment.rank_by_destination {
                    o.motion.navigation.requested_destination
                        .or_else(|| o.movement.path.last().copied())?
                } else {
                    *o.movement.path.last()?
                };
                // Whoever is already rolling just goes on.
                (o.physical_velocity().xz().length() < 1.)
                    .then(|| (o.get_position().xz().distance(to.xz()), *id))
            })
            .collect();
        ways.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0)));
        let count = ways.len() as f32;
        for (rank, (_, id)) in ways.into_iter().enumerate() {
            let wait = 8. * rank as f32 / count + 2. * super::gunnery::noise(id.0, 33);
            if wait >= 1. {
                self.logistics.field_operations.fieldcraft.room.lingers.insert(id, now + wait as u32);
            }
        }
    }

    pub(crate) fn is_formation_post(&self, id: ObjectId, at: Vec3) -> bool {
        self.logistics.field_operations.fieldcraft.room.bound_for(id, at.xz())
    }

    /// Reserve only live destinations of the issuing player's other groups.
    /// An interrupted order can leave a berth until the next trading tick.
    pub(crate) fn include_incoming_group(
        &self,
        ids: &mut Vec<ObjectId>,
        player: u32,
        destination: Vec3,
        reach: f32,
    ) {
        for (&id, berth) in &self.logistics.field_operations.fieldcraft.room.berths {
            if berth.at.distance_squared(destination.xz()) > reach * reach {
                continue;
            }
            let Some(unit) = self.objects.get(&id) else {
                continue;
            };
            if unit.owner_player_id == Some(player)
                && unit.ai_state() == AIState::Moving
                && unit.is_alive()
                && unit.transit.contained_by.is_none()
                && !reserved_leg(unit)
                && unit
                    .motion.navigation.requested_destination
                    .is_some_and(|goal| goal.xz().distance_squared(berth.at) < 4.)
            {
                ids.push(id);
            }
        }
    }

    /// These were sent off together, each to his own place.
    pub(crate) fn share_berths(&mut self, ids: &[ObjectId]) {
        let places: Vec<_> = ids
            .iter()
            .filter_map(|&id| {
                let o = self
                    .objects
                    .get(&id)
                    .filter(|o| !o.is_kind_of(KindOf::Aircraft))?;
                Some((id, o.motion.navigation.requested_destination?.xz()))
            })
            .collect();
        self.logistics.field_operations.fieldcraft.room.assign(places.into_iter());
    }

    /// Retry briefly if a passing unit still occupies the return path.
    pub(super) fn go_back(&mut self) {
        let now = self.timing.frame;
        let mut errands = std::mem::take(&mut self.logistics.field_operations.fieldcraft.room.errands);
        errands.retain(|&id, errand| {
            let Some(o) = self.objects.get(&id).filter(|o| {
                o.is_alive() && o.ai_state() == AIState::Idle && o.transit.contained_by.is_none()
            }) else {
                return false;
            };
            if now.wrapping_sub(errand.since) < 20 {
                return true;
            }
            // The collision timeout lasts ten seconds even for a short sidestep.
            // Once the path is finished, a clear post can be reclaimed now.
            if o.motion.movement_yield.is_moving_away() && o.movement.target_position.is_some() {
                return true;
            }
            let at = o.get_position().xz();
            // Being issued a return path does not mean the walker arrived.
            // A second contact can interrupt that path before completion.
            if errand.tries >= 3
                || at.distance(errand.post) < 3.
                || (errand.back && !self.logistics.field_operations.fieldcraft.room.bound_for(id, errand.post))
            {
                return false;
            }
            let taken = |position| self.return_lane_occupied(o, position);
            errand.since = now;
            errand.tries += 1;
            if taken(errand.post)
                || (at.distance(errand.post) > 30. && taken(at.lerp(errand.post, 0.5)))
            {
                return true;
            }
            errand.back = true;
            let post = errand.post;
            self.stroll(id, id, post)
        });
        self.logistics.field_operations.fieldcraft.room.errands = errands;
    }

    fn return_lane_occupied(&self, mover: &Object, at: Vec2) -> bool {
        const INFANTRY_CLEARANCE: f32 = 3.;
        let width = if mover.is_kind_of(KindOf::Infantry) {
            INFANTRY_CLEARANCE
        } else {
            mover.geometry_info().minor_radius
        };
        self.partition_manager
            .ids_in_radius(at.x, at.y, 24.)
            .into_iter()
            .any(|other| {
                if other == mover.id.0 {
                    return false;
                }
                let Some(unit) = self.objects.get(&ObjectId(other)) else {
                    return false;
                };
                let infantry = unit.is_kind_of(KindOf::Infantry);
                let reach = if infantry {
                    INFANTRY_CLEARANCE
                } else {
                    unit.geometry_info().major_radius
                };
                (infantry || unit.is_kind_of(KindOf::Vehicle))
                    && !unit.is_kind_of(KindOf::Aircraft)
                    && unit.motion.pathfind_layer == mover.motion.pathfind_layer
                    && unit.is_alive()
                    && unit.transit.contained_by.is_none()
                    && unit.get_position().xz().distance(at) < reach + width
            })
    }

    pub(crate) fn note_held_up(&self, room: &mut ElbowRoom) {
        room.held_up = self
            .objects
            .registered()
            // Even at zero ticks the reference point determines the next
            // six units of progress and the frame a driver starts yielding.
            .filter(|(_, o)| o.motion.blocking.standstill != (Vec3::ZERO, 0))
            .map(|(&id, o)| (id, o.motion.blocking.standstill.0, o.motion.blocking.standstill.1))
            .collect();
        room.held_up.sort_unstable_by_key(|h| h.0);
        room.spins = self
            .objects
            .registered()
            .filter(|(_, o)| o.motion.blocking.spin.1 != 0. && o.motion.blocking.spin.0 + 1 >= self.timing.frame)
            .map(|(&id, o)| (id, o.motion.blocking.spin.0, o.motion.blocking.spin.1))
            .collect();
        room.spins.sort_unstable_by_key(|s| s.0);
    }

    pub(crate) fn restore_held_up(&mut self) {
        for (id, at, ticks) in std::mem::take(&mut self.logistics.field_operations.fieldcraft.room.held_up) {
            if let Some(o) = self.objects.get_mut(&id) {
                o.motion.blocking.standstill = (at, ticks);
            }
        }
        for (id, frame, rate) in std::mem::take(&mut self.logistics.field_operations.fieldcraft.room.spins) {
            if let Some(o) = self.objects.get_mut(&id) {
                o.motion.blocking.spin = (frame, rate);
            }
        }
    }
}

#[cfg(test)]
mod tests;
