//! Room to stand and room to pass. Parked vehicles never stay inside each
//! other, and nobody stands before an obstacle for good: whoever has got
//! nowhere for a while walks around it, or stops if he is as good as there.
//!
//! Enhanced rules only.
use super::{AIState, GameLogic, KindOf, Object, ObjectId};
use generals_game_domain::math::PortableMath as _;
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::BTreeMap;

/// On the way to a place of its own, or done with that for now.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Shuffle { to: Option<Vec2>, since: u32, tries: u32 }

/// Someone under way, and where he was when he last made progress.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Stall {
    /// What was left of the way then, along the route of that time.
    left: f32,
    route: u32,
    since: u32,
    bound: Vec2,
    tries: u32,
}

/// How far he still has to go. A route that ends short of the goal is no way
/// there, so the gap counts several times.
fn way_left(o: &Object, bound: Vec2) -> f32 {
    let (mut from, mut left) = (o.get_position().xz(), 0.);
    for (_, node) in o.movement.path.iter_from_raw(o.movement.path_cursor.current()) {
        left += from.distance(node.position.xz());
        from = node.position.xz();
    }
    left + 4. * from.distance(bound)
}

/// Stepped aside for somebody, and where he came from.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Errand { post: Vec2, pub(super) since: u32, back: bool, tries: u8 }

/// His place in a group that was sent somewhere together.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Berth { order: u32, at: Vec2, slow: u8, mass: bool }

/// A one-lane gap in use: its middle, the way through, half its length, its
/// width, and whose turn it is, going along the axis or against it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Gap {
    pub(super) at: Vec2, pub(super) axis: Vec2, pub(super) half: f32, pub(super) width: f32,
    pub(super) flow: f32, pub(super) seen: u32,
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

    /// A group sets out, everyone for his own place.
    pub(super) fn assign(&mut self, places: impl ExactSizeIterator<Item = (ObjectId, Vec2)>) {
        self.orders = self.orders.wrapping_add(1);
        let order = self.orders;
        let threshold = generals_sim::object::group_movement::MASS_ORDER;
        let mass = places.len() >= threshold || (places.len() >= threshold / 2 && self.berths.len() >= threshold);
        for (id, at) in places {
            // A fresh order supersedes any pending walk back to the old post.
            self.errands.remove(&id);
            self.shuffles.remove(&id);
            self.berths.insert(id, Berth { order, at, slow: 0, mass });
        }
    }

    /// On his way to the place he was given in his group, and to nothing else.
    pub(super) fn bound_for(&self, id: ObjectId, to: Vec2) -> bool {
        self.berths.get(&id).is_some_and(|b| b.at.distance(to) < 2.)
    }

    /// Only a live, unmodified ground order may use coordinated movement.
    pub(super) fn marching(&self, o: &Object) -> bool {
        o.ai_state() == AIState::Moving && !o.movement_yield.is_moving_away()
            && !o.moving_backwards && !o.is_kind_of(KindOf::Aircraft)
            && matches!(o.loco_appearance, super::LocomotorAppearance::LegsTwo
                | super::LocomotorAppearance::Treads | super::LocomotorAppearance::WheelsFour
                | super::LocomotorAppearance::Motorcycle)
            && !reserved_leg(o)
            && o.requested_destination.is_some_and(|goal| self.berths.get(&o.id)
                .is_some_and(|b| b.mass && b.at.distance_squared(goal.xz()) < 4.))
    }

    // A halted rank is still part of its formation. Other members must
    // be able to filter past its parked hull on the way to the far side.
    pub(super) fn in_rank(&self, o: &Object) -> bool {
        if o.ai_state() == AIState::Idle {
            return self.berths.get(&o.id).is_some_and(|b| b.mass && b.at.distance_squared(o.get_position().xz()) < 40. * 40.);
        }
        self.marching(o)
    }

    /// Under way, and no closer to the goal for a second and a half.
    pub(super) fn stalled(&self, id: ObjectId, now: u32) -> bool {
        self.stalls.get(&id).is_some_and(|s| s.tries > 0 || now >= s.since + 45)
    }

    pub(super) fn errand(&self, id: ObjectId) -> Option<Errand> { self.errands.get(&id).copied() }

    /// Only an assigned parking space constrains courtesy steps. Unposted
    /// bystanders may need to clear the full width of a passing column.
    pub(super) fn yield_post(&self, id: ObjectId, at: Vec2) -> Option<Vec2> {
        self.berths.get(&id).map(|b| b.at)
            .filter(|post| post.distance_squared(at) <= 48. * 48.)
    }

    /// Remember the place he leaves, unless he is away from it already.
    pub(super) fn ask(&mut self, id: ObjectId, from: Vec2, now: u32) {
        let errand = self.errands.entry(id).or_insert(Errand { post: from, since: now, back: false, tries: 0 });
        (errand.since, errand.back) = (now, false);
    }
}

/// These legs belong to a combat, scripted, hazard avoidance or approach
/// controller. Steering can request room, but formation shortcuts and
/// retries must not replace the leg with a plain move.
pub(super) fn reserved_leg(o: &Object) -> bool {
    o.is_exact_path || o.is_attack_path || o.is_safe_path || o.is_approach_path
        || o.unit_ai_runtime.linked_waypoint().is_some()
}

/// Driving to or from a dock is a journey like any other.
pub(super) fn hauling(o: &Object) -> bool {
    matches!(o.ai_state(), AIState::Gathering | AIState::ReturningResources) && o.movement.path_cursor.current().is_some()
}

// A cell spans the largest possible separation. Link each arrival to
// earlier neighbours only, so no pair is resolved twice in a round.
// In a pileup the solver gets another neighbourhood after each push.
// Limit work even if thousands spawn at precisely the same position.
#[derive(Default)]
struct ParkingGrid {
    // A busy bridge must not consume the ground lane's neighbour window.
    heads: game_engine::common::fast_hash::FxHashMap<(i32, i32, u8), usize>,
    previous: Vec<usize>,
}

impl ParkingGrid {
    const WINDOW: usize = 16;

    fn reset(&mut self, n: usize) {
        self.heads.clear();
        self.previous.resize(n, usize::MAX);
    }

    fn visit(&mut self, i: usize, scaled: Vec2, layer: u8, mut pair: impl FnMut(usize)) {
        let (x, y) = (scaled.x.floor() as i32, scaled.y.floor() as i32);
        for row in y.saturating_sub(1)..=y.saturating_add(1) {
            for col in x.saturating_sub(1)..=x.saturating_add(1) {
                let Some(&head) = self.heads.get(&(col, row, layer)) else { continue };
                let mut j = head;
                for _ in 0..Self::WINDOW {
                    pair(j);
                    j = self.previous[j];
                    if j == usize::MAX { break; }
                }
            }
        }
        self.previous[i] = self.heads.insert((x, y, layer), i).unwrap_or(usize::MAX);
    }
}

impl GameLogic {
    /// A group sets off from the front to the back, within a third of a second.
    pub(crate) fn ripple_start(&mut self, group: &[ObjectId]) {
        let now = self.frame;
        self.fieldcraft.room.lingers.retain(|_, until| now < *until);
        if group.len() < 4 || !self.motion_rules.enhanced() { return; }
        let mut ways: Vec<(f32, ObjectId)> = group.iter().filter_map(|id| {
            let o = self.objects.get(id)?;
            let to = *o.movement.path.last()?;
            // Whoever is already rolling just goes on.
            (o.movement.velocity.xz().length() < 1.).then(|| (o.get_position().xz().distance(to.xz()), *id))
        }).collect();
        ways.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0)));
        let count = ways.len() as f32;
        for (rank, (_, id)) in ways.into_iter().enumerate() {
            let wait = 8. * rank as f32 / count + 2. * super::gunnery::noise(id.0, 33);
            if wait >= 1. { self.fieldcraft.room.lingers.insert(id, now + wait as u32); }
        }
    }

    /// Vehicles left standing against each other make room, all in one go: a
    /// single look gives every hull of the crowd its final place, and the ones
    /// with the longest way, on the outside, leave first. Whoever cannot get
    /// there stays where he is and is left in peace for a while.
    pub(super) fn make_room(&mut self) {
        struct Hull { id: ObjectId, at: Vec2, from: Vec2, radius: f32, layer: u8, fixed: bool, displaced: bool }
        let now = self.frame;
        let mut shuffles = std::mem::take(&mut self.fieldcraft.room.shuffles);
        shuffles.retain(|&id, shuffle| {
            let Some(o) = self.objects.get(&id) else { return false };
            if shuffle.to.is_none() && o.ai_state() != AIState::Idle { return false; }
            if shuffle.to.is_none() { return true; }
            let on_the_way = o.ai_state() == AIState::Moving && !reserved_leg(o)
                && o.requested_destination.zip(shuffle.to).is_some_and(|(goal, to)| goal.xz().distance(to) < 12.);
            if on_the_way && now < shuffle.since + 120 { return true; }
            if on_the_way { self.fieldcraft.halt.push(id); }
            *shuffle = Shuffle { to: None, since: now, tries: shuffle.tries };
            true
        });
        let mut hulls: Vec<_> = self.objects.registered().filter_map(|(_, o)| {
            if !o.is_kind_of(KindOf::Vehicle) || o.is_kind_of(KindOf::Aircraft) || o.is_kind_of(KindOf::Immobile)
                || !o.is_alive() || o.status.destroyed || o.contained_by.is_some() || o.is_disabled() || o.owner_player_id.is_none()
            {
                return None;
            }
            let shuffle = shuffles.get(&o.id);
            let from = o.get_position().xz();
            let bound = shuffle.and_then(|s| s.to);
            let parked = o.ai_state() == AIState::Idle && !self.fieldcraft.room.errands.contains_key(&o.id) && !o.status.using_ability && o.movement.velocity.xz().length_squared() < 1.;
            (parked || bound.is_some()).then(|| Hull {
                id: o.id, at: bound.unwrap_or(from), from, radius: o.geometry_info().bounding_circle_radius(),
                layer: o.pathfind_layer, displaced: false,
                fixed: self.fieldcraft.room.in_rank(o) || shuffle.is_some_and(|s| s.to.is_some() || now < s.since + (450 << s.tries.min(6))) || !o.can_move() || o.works_on().is_some(),
            })
        }).collect();
        if hulls.iter().all(|h| h.fixed) {
            self.fieldcraft.room.shuffles = shuffles;
            return;
        }
        let reach = 2. * hulls.iter().map(|h| h.radius).fold(0., f32::max) + 6.;
        let mut parking = ParkingGrid::default();
        for round in 0..60 {
            parking.reset(hulls.len());
            let mut again = false;
            for n in 0..hulls.len() {
                let i = (n + round * ParkingGrid::WINDOW) % hulls.len();
                parking.visit(i, hulls[i].at / reach, hulls[i].layer, |j| {
                    let (a, b) = (&hulls[i], &hulls[j]);
                    let apart = a.at - b.at;
                    if a.fixed && b.fixed { return; }
                    let room = 0.8 * (a.radius + b.radius) - apart.length();
                    // Only an overlap starts a shuffle. The extra clearance
                    // follows displaced hulls, never a pileup in another base.
                    let overlap = room > 1.;
                    if room <= -5. || (!overlap && !a.displaced && !b.displaced) { return; }
                    // A newly displaced neighbor may already have had its
                    // turn this round. Fixed obstacles never pass the push on.
                    again |= overlap || (!a.fixed && !a.displaced) || (!b.fixed && !b.displaced);
                    let push = apart.try_normalize().unwrap_or_else(|| Vec2::from_angle(a.id.0 as f32 * 2.4)) * (room + 5.);
                    let (mine, theirs) = match (a.fixed, b.fixed) { (true, _) => (0., 1.), (_, true) => (1., 0.), _ => (0.5, 0.5) };
                    hulls[i].at += push * mine;
                    hulls[j].at -= push * theirs;
                    hulls[i].displaced = mine > 0.;
                    hulls[j].displaced = theirs > 0.;
                });
            }
            if !again {
                if round == 0 {
                    self.fieldcraft.room.shuffles = shuffles;
                    return;
                }
                break;
            }
        }
        hulls.retain(|h| !h.fixed && h.at.distance_squared(h.from) > 6.);
        hulls.sort_unstable_by(|a, b| b.at.distance_squared(b.from).total_cmp(&a.at.distance_squared(a.from)).then(a.id.0.cmp(&b.id.0)));
        for hull in hulls.into_iter().take(24) {
            let Some(o) = self.objects.get(&hull.id) else { continue };
            let to = Vec3::new(hull.at.x, o.get_position().y, hull.at.y);
            let grid = &self.pathfinding_system.grid;
            let cell = grid.world_to_grid(to);
            let open = grid.is_valid_pos(cell) && grid.cell_passable_for(cell, o.ground_surfaces(), false);
            let goes = open && self.unit_command_script_move_to(hull.id, to);
            // Every further try waits twice as long: a crowd that has no more
            // room to give comes to rest anyway.
            let tries = shuffles.get(&hull.id).map_or(0, |s| s.tries + 1);
            shuffles.insert(hull.id, Shuffle { to: goes.then_some(hull.at), since: now, tries });
        }
        self.fieldcraft.room.shuffles = shuffles;
    }

    pub(crate) fn is_formation_post(&self, id: ObjectId, at: Vec3) -> bool {
        self.fieldcraft.room.bound_for(id, at.xz())
    }

    /// Reserve only live destinations of the issuing player's other groups.
    /// An interrupted order can leave a berth until the next trading tick.
    pub(crate) fn include_incoming_group(
        &self, ids: &mut Vec<ObjectId>, player: u32, destination: Vec3, reach: f32,
    ) {
        for (&id, berth) in &self.fieldcraft.room.berths {
            if berth.at.distance_squared(destination.xz()) > reach * reach { continue; }
            let Some(unit) = self.objects.get(&id) else { continue };
            if unit.owner_player_id == Some(player) && unit.ai_state() == AIState::Moving
                && unit.is_alive() && unit.contained_by.is_none() && !reserved_leg(unit)
                && unit.requested_destination.is_some_and(|goal| goal.xz().distance_squared(berth.at) < 4.)
            {
                ids.push(id);
            }
        }
    }

    /// These were sent off together, each to his own place.
    pub(crate) fn share_berths(&mut self, ids: &[ObjectId]) {
        let places: Vec<_> = ids.iter().filter_map(|&id| {
            let o = self.objects.get(&id).filter(|o| !o.is_kind_of(KindOf::Aircraft))?;
            Some((id, o.requested_destination?.xz()))
        }).collect();
        self.fieldcraft.room.assign(places.into_iter());
    }

    /// Two of a kind in the same group trade places when that saves both the
    /// trouble of getting past each other: whoever already stands moves up,
    /// and the one behind takes the place that falls free.
    pub(super) fn trade_places(&mut self) {
        struct Mate { id: ObjectId, at: Vec2, berth: Berth, size: f32, man: bool, parked: bool, layer: u8 }
        if self.fieldcraft.room.berths.is_empty() { return; }
        let mut berths = std::mem::take(&mut self.fieldcraft.room.berths);
        let mut mates: Vec<Mate> = Vec::new();
        berths.retain(|&id, berth| {
            let Some(o) = self.objects.get(&id).filter(|o| o.is_alive() && o.contained_by.is_none()) else { return false };
            let at = o.get_position().xz();
            let man = o.is_kind_of(KindOf::Infantry);
            let size = if man { 5. } else { o.geometry_info().bounding_circle_radius() };
            if o.ai_state() == AIState::Moving && reserved_leg(o) { return false; }
            let parked = match o.ai_state() {
                AIState::Moving if o.movement_yield.is_moving_away() => return true,
                AIState::Idle if !man && o.movement_yield.is_moving_away() => return true,
                AIState::Moving if o.requested_destination.is_some_and(|to| to.xz().distance(berth.at) < 2.) => false,
                AIState::Idle if at.distance(berth.at) < 2.5 * size => true,
                _ => return false,
            };
            // Mass ranks are assigned once. Per-pair retries for hundreds
            // of neighbours would keep replacing routes that are in use.
            if berth.mass { return true; }
            let slow = o.movement.velocity.xz().length() < 0.35 * o.effective_max_speed();
            berth.slow = if !parked && slow && !o.waiting_for_path { (berth.slow + 1).min(40) } else { 0 };
            mates.push(Mate { id, at, berth: *berth, size, man, parked, layer: o.pathfind_layer });
            true
        });
        // Only small orders trade. Keep unrelated orders out of each
        // other’s search even when they form one long vertical queue.
        mates.sort_unstable_by(|a, b| a.berth.order.cmp(&b.berth.order)
            .then_with(|| a.at.x.total_cmp(&b.at.x)).then(a.id.0.cmp(&b.id.0)));
        let mut moves = Vec::new();
        for i in 0..mates.len() {
            if mates[i].parked || moves.len() >= 24 { continue; }
            let me = &mates[i];
            let left = me.at.distance(me.berth.at);
            let reach = 3.2 * me.size;
            let lo = mates.partition_point(|m| m.berth.order < me.berth.order
                || (m.berth.order == me.berth.order && m.at.x < me.at.x - reach));
            let best = (lo..mates.len()).take_while(|&k| mates[k].berth.order == me.berth.order
                && mates[k].at.x <= me.at.x + reach).filter(|&k| {
                let you = &mates[k];
                k != i && you.man == me.man && you.layer == me.layer
                    && (you.size - me.size).abs() < 0.05 * me.size && you.at.distance(me.at) < reach
                    // Preserve the line assigned to each unit type. Similar
                    // footprints alone let a light vehicle trade into the tank line.
                    && self.objects[&me.id].owner_player_id == self.objects[&you.id].owner_player_id
                    && self.objects[&me.id].template_name == self.objects[&you.id].template_name
            }).filter_map(|k| {
                let you = &mates[k];
                let now = left + if you.parked { 0. } else { you.at.distance(you.berth.at) };
                let then = me.at.distance(you.berth.at) + you.at.distance(me.berth.at);
                // Behind one who stands it is worth it as soon as the queue
                // stops, provided he really is nearer to the far place.
                let blocked = you.parked && me.berth.slow >= 2 && you.at.distance(me.berth.at) + 0.3 * me.size < left
                    && (you.at - me.at).dot(me.berth.at - me.at) > 0.6 * you.at.distance(me.at) * left;
                let gain = now - then + if blocked { 0.7 * me.size } else { 0. };
                let least = if you.parked && !blocked { f32::INFINITY } else if you.parked { 0. } else { 3. * me.size };
                (gain > least).then_some((gain, k))
            }).max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
            let Some((_, k)) = best else { continue };
            let (mine, yours) = (mates[i].berth.at, mates[k].berth.at);
            (mates[i].berth.at, mates[k].berth.at) = (yours, mine);
            (mates[i].berth.slow, mates[k].berth.slow) = (0, 0);
            mates[k].parked = false;
            moves.extend([i, k]);
        }
        moves.sort_unstable();
        moves.dedup();
        for m in moves.into_iter().map(|i| &mates[i]) {
            let Some(height) = self.objects.get(&m.id).map(|o| o.get_position().y) else { continue };
            berths.insert(m.id, m.berth);
            let to = Vec3::new(m.berth.at.x, height, m.berth.at.y);
            let to = to.with_y(self.terrain_ground_height_at(to).unwrap_or(height));
            if self.assign_player_move_path(m.id, to, &[]) {
                let now = self.frame;
                if let Some(o) = self.objects.get_mut(&m.id) {
                    o.set_ai_state(AIState::Moving, now, &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events));
                }
                self.fieldcraft.room.stalls.remove(&m.id);
                self.fieldcraft.room.errands.remove(&m.id);
            }
        }
        self.fieldcraft.room.berths = berths;
    }

    /// Whoever stepped aside goes back once the others are through. A place
    /// somebody else has taken meanwhile is given up without a fuss.
    pub(super) fn go_back(&mut self) {
        let now = self.frame;
        let mut errands = std::mem::take(&mut self.fieldcraft.room.errands);
        errands.retain(|&id, errand| {
            let Some(o) = self.objects.get(&id).filter(|o| o.is_alive() && o.ai_state() == AIState::Idle && o.contained_by.is_none()) else { return false };
            if now.wrapping_sub(errand.since) < 20 { return true; }
            // The collision timeout lasts ten seconds even for a short sidestep.
            // Once the path is finished, a clear post can be reclaimed now.
            if o.movement_yield.is_moving_away() && o.movement.target_position.is_some() { return true; }
            let at = o.get_position().xz();
            if errand.back || errand.tries > 2 || at.distance(errand.post) < 3. { return false; }
            let room = if o.is_kind_of(KindOf::Infantry) { 3. } else { o.geometry_info().minor_radius };
            // Straight back, if the way and the place are free.
            let taken = |p: Vec2| self.partition_manager.ids_in_radius(p.x, p.y, 24.).into_iter().any(|other| {
                other != id.0 && self.objects.get(&ObjectId(other)).is_some_and(|b| {
                    let g = b.geometry_info();
                    let size = if b.is_kind_of(KindOf::Infantry) { 3. } else { g.major_radius };
                    (b.is_kind_of(KindOf::Infantry) || b.is_kind_of(KindOf::Vehicle)) && !b.is_kind_of(KindOf::Aircraft)
                        && b.pathfind_layer == o.pathfind_layer && b.is_alive()
                        && b.contained_by.is_none() && b.get_position().xz().distance(p) < size + room
                })
            });
            errand.since = now;
            errand.tries += 1;
            if taken(errand.post) || (at.distance(errand.post) > 30. && taken(at.lerp(errand.post, 0.5))) { return true; }
            errand.back = true;
            let post = errand.post;
            self.stroll(id, id, post)
        });
        self.fieldcraft.room.errands = errands;
    }

    pub(crate) fn note_held_up(&self, room: &mut ElbowRoom) {
        room.held_up = self.objects.registered().filter(|(_, o)| o.standstill.1 > 0).map(|(&id, o)| (id, o.standstill.0, o.standstill.1)).collect();
        room.held_up.sort_unstable_by_key(|h| h.0);
        room.spins = self.objects.registered().filter(|(_, o)| o.spin.1 != 0. && o.spin.0 + 1 >= self.frame).map(|(&id, o)| (id, o.spin.0, o.spin.1)).collect();
        room.spins.sort_unstable_by_key(|s| s.0);
    }

    pub(crate) fn restore_held_up(&mut self) {
        for (id, at, ticks) in std::mem::take(&mut self.fieldcraft.room.held_up) {
            if let Some(o) = self.objects.get_mut(&id) { o.standstill = (at, ticks); }
        }
        for (id, frame, rate) in std::mem::take(&mut self.fieldcraft.room.spins) {
            if let Some(o) = self.objects.get_mut(&id) { o.spin = (frame, rate); }
        }
    }

    /// Someone who has got nowhere for a while: near his goal he is content,
    /// farther off he looks for another way with the jam before his eyes.
    pub(super) fn think_again(&mut self) {
        let now = self.frame;
        let last = std::mem::take(&mut self.fieldcraft.room.stalls);
        let mut stalls = BTreeMap::new();
        let mut stuck = Vec::new();
        for (_, o) in self.objects.awake() {
            if !(o.is_kind_of(KindOf::Infantry) || o.is_kind_of(KindOf::Vehicle)) || o.is_kind_of(KindOf::Aircraft)
                || !(o.ai_state() == AIState::Moving || hauling(o)) || !o.is_alive() || o.contained_by.is_some() || o.is_disabled()
                || o.waiting_for_path || o.owner_player_id.is_none() || o.unit_ai_runtime.linked_waypoint().is_some()
                || o.is_exact_path || o.is_safe_path || o.is_attack_path || o.movement_yield.is_moving_away()
                || (o.is_approach_path && !hauling(o))
                || o.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
            {
                continue;
            }
            let Some(bound) = o.requested_destination.or(o.movement.path.last().copied()).map(|p| p.xz()) else { continue };
            let left = way_left(o, bound);
            // A dock names a new spot for every side one comes from.
            let same = if hauling(o) { 80. } else { 0. };
            let mut stall = last.get(&o.id).copied().filter(|s| s.bound.distance(bound) <= same)
                .map(|s| Stall { bound, ..s })
                .unwrap_or(Stall { left, route: o.path_timestamp, since: now, bound, tries: 0 });
            // Progress counts along the way, not in circles. The way itself may
            // well lead away from the goal first.
            if stall.route != o.path_timestamp { (stall.left, stall.route) = (left, o.path_timestamp); }
            else if left + 5. < stall.left { (stall.left, stall.since) = (left, now); }
            // A bend hidden beneath a parked hull needs a new route.
            // On the final leg give the walker time to round the shoulder
            // before replacing a route that already leads to the post.
            let at_posts = o.is_kind_of(KindOf::Infantry)
                && o.get_position().xz().distance_squared(bound) < 60. * 60.
                && self.fieldcraft.room.bound_for(o.id, bound);
            let patience = if self.fieldcraft.room.marching(o) || (at_posts && o.movement.has_next_path_node()) {
                30
            } else if at_posts {
                60
            } else {
                75
            };
            if now >= stall.since + patience { stuck.push((o.id, stall, o.get_position())); }
            stalls.insert(o.id, stall);
        }
        // A full retry budget gives the oldest jam priority, then stable
        // object identity. New stalls cannot starve a later roster entry.
        stuck.sort_unstable_by_key(|(id, stall, _)| (stall.since, id.0));
        let limit = if self.fieldcraft.room.berths.len() >= generals_sim::object::group_movement::MASS_ORDER { 48 } else { 12 };
        for (id, stall, at) in stuck.into_iter().take(limit) {
            let Some(o) = self.objects.get(&id) else { continue };
            let hauls = hauling(o);
            // A failed search never moves the goal closer. A retry used
            // to grow the arrival radius to 56, even across a solid wall.
            let tolerance = if o.is_kind_of(KindOf::Infantry) { 5. } else {
                o.geometry_info().major_radius.clamp(5., 11.)
            };
            let to = Vec3::new(stall.bound.x, at.y, stall.bound.y);
            // The pathfinder can assign infantry a free point beside
            // their formation post. A man already at that adjusted end
            // should not retry the occupied post forever. Require both
            // the original post and the adjusted end to be nearby.
            let at_adjusted_post = o.is_kind_of(KindOf::Infantry)
                && self.fieldcraft.room.bound_for(id, stall.bound)
                && at.xz().distance(stall.bound) < 2. * tolerance
                && !o.movement.has_next_path_node()
                && o.movement.path.last().is_some_and(|end| at.xz().distance(end.xz()) < tolerance);
            if !hauls && (at.xz().distance(stall.bound) < tolerance || at_adjusted_post)
                && self.pathfinding_system.grid.ground_leg_clear(
                    at, to, o.ground_surfaces(), o.crusher_level > 0,
                )
            {
                stalls.remove(&id);
                self.fieldcraft.halt.push(id);
                continue;
            }
            if hauls { self.assign_unit_approach_path(id, to); } else { self.assign_unit_path(id, to, &[]); }
            stalls.insert(id, Stall { since: now + 20 * stall.tries.min(8), tries: stall.tries + 1, ..stall });
        }
        self.fieldcraft.room.stalls = stalls;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Team, ThingTemplate};
    use generals_sim::world_rules::MotionRules;

    #[test]
    fn mass_order_survives_a_save_and_reassigning_one_member_clears_only_its_rank() {
        let mut room = ElbowRoom::default();
        room.assign((1..2001).map(|i| (ObjectId(i), Vec2::new(i as f32, 0.))));
        let bytes = generals_save::encode(&room).unwrap();
        let mut restored: ElbowRoom = generals_save::decode(&bytes).unwrap();
        assert_eq!(restored, room);
        restored.assign([(ObjectId(55), Vec2::Y)].into_iter());
        assert!(!restored.berths[&ObjectId(55)].mass);
        assert!(restored.berths[&ObjectId(56)].mass);
        assert!(restored.bound_for(ObjectId(55), Vec2::Y));
    }

    #[test]
    fn repeated_courtesy_steps_keep_the_assigned_origin_until_a_new_order() {
        let mut room = ElbowRoom::default();
        let id = ObjectId(11);
        room.ask(id, Vec2::ZERO, 0);
        assert_eq!(room.yield_post(id, Vec2::X), None, "an unassigned bystander may clear the lane");
        room.assign([(id, Vec2::ZERO)].into_iter());
        room.ask(id, Vec2::X * 2., 1);
        room.ask(id, Vec2::X * 15., 20);
        assert_eq!(room.yield_post(id, Vec2::X * 20.), Some(Vec2::ZERO));
        room.assign([(id, Vec2::X * 300.)].into_iter());
        assert_eq!(room.yield_post(id, Vec2::X * 20.), None);
        assert!(room.errand(id).is_none());
    }

    #[test]
    fn parking_looks_across_cell_edges_and_bounds_work_in_a_pileup() {
        let mut grid = ParkingGrid::default();
        grid.reset(3);
        let mut seen = Vec::new();
        for (i, x) in [-0.1, 0.1, 1.01].into_iter().enumerate() {
            grid.visit(i, Vec2::splat(x), 0, |j| seen.push((i, j)));
        }
        assert_eq!(seen, [(1, 0), (2, 1)]);
        for n in [1000, 1200, 2000] {
            grid.reset(n);
            let mut work = 0;
            for i in 0..n {
                grid.visit(i, Vec2::ZERO, 0, |j| {
                    assert!(j < i);
                    work += 1;
                });
            }
            assert_eq!(work, (0..n).map(|i| i.min(ParkingGrid::WINDOW)).sum::<usize>());
        }
    }

    fn parked_tanks(xs: &[f32]) -> (GameLogic, Vec<ObjectId>) {
        let mut logic = GameLogic::new();
        logic.motion_rules = MotionRules::Enhanced;
        logic.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
        let mut tank = ThingTemplate::new("RoomTank");
        tank.add_kind_of(KindOf::Vehicle).add_kind_of(KindOf::Selectable).set_health(400.);
        logic.templates.insert("RoomTank".into(), tank);
        let ids: Vec<_> = xs.iter().map(|&x| {
            logic.create_object("RoomTank", Team::USA, Vec3::new(x, 0., 400.)).unwrap()
        }).collect();
        for id in &ids {
            let tank = logic.objects.get_mut(id).unwrap();
            tank.owner_player_id = Some(1);
            tank.movement.max_speed = 30.;
            let mut shape = *tank.geometry_info();
            shape.major_radius = 12.;
            tank.set_geometry_info_with_partition_owner(shape.to_host_geometry(), &mut logic.partition_manager);
            let (id, at) = (id.0, tank.get_position());
            logic.partition_manager.register_object_at(id, at.x, at.z);
        }
        (logic, ids)
    }

    #[test]
    fn parked_tanks_only_make_room_on_their_own_layer() {
        use generals_sim::pathfinding::PathfindLayerEnum;
        let (mut world, ids) = parked_tanks(&[400., 403.]);
        world.set_owned_pathfinder_layer(ids[1], PathfindLayerEnum::Bridge1 as u8);
        world.make_room();
        assert!(world.fieldcraft.room.shuffles.is_empty());
        for id in &ids {
            assert_eq!(world.objects[id].ai_state(), AIState::Idle);
            assert!(world.objects[id].requested_destination.is_none());
        }

        world.set_owned_pathfinder_layer(ids[1], PathfindLayerEnum::Ground as u8);
        world.make_room();
        assert!(ids.iter().all(|id| world.fieldcraft.room.shuffles.contains_key(id)));
    }

    #[test]
    fn crossing_berths_do_not_trade_across_a_bridge_or_after_capture() {
        use generals_sim::pathfinding::PathfindLayerEnum;
        for separate_layers in [true, false] {
            let (mut world, ids) = parked_tanks(&[396., 424.]);
            let goals = [Vec3::new(445., 0., 400.), Vec3::new(375., 0., 400.)];
            for (&id, goal) in ids.iter().zip(goals) {
                world.set_ai_state_decision_aware_for_test(id, AIState::Moving);
                world.host_object_mut(id).unwrap().requested_destination = Some(goal);
            }
            world.share_berths(&ids);
            if separate_layers {
                world.set_owned_pathfinder_layer(ids[1], PathfindLayerEnum::Bridge1 as u8);
            } else {
                world.host_object_mut(ids[1]).unwrap().owner_player_id = Some(2);
            }
            world.trade_places();
            for (&id, goal) in ids.iter().zip(goals) {
                assert!(world.fieldcraft.room.bound_for(id, goal.xz()));
                assert_eq!(world.objects[&id].requested_destination, Some(goal));
            }
        }
    }

    #[test]
    fn parking_pressure_reaches_nearby_hulls_but_not_a_distant_base() {
        // Radius 12 gives an overlap threshold of 18.2 and a clearance
        // distance of 24.2. The pair at 400 and 419 is content as it stands.
        let (mut quiet, _) = parked_tanks(&[400., 419.]);
        quiet.make_room();
        assert!(quiet.fieldcraft.room.shuffles.is_empty());

        // The vehicle at 139 is visited before its neighbor at 117 is
        // pushed toward it by the vehicle at 100. It needs a second pass.
        let (mut world, ids) = parked_tanks(&[400., 419., 139., 117., 100.]);
        world.make_room();
        for id in &ids[..2] {
            assert!(!world.fieldcraft.room.shuffles.contains_key(id));
            assert_eq!(world.objects[id].ai_state(), AIState::Idle);
            assert!(world.objects[id].requested_destination.is_none());
        }
        assert!(world.fieldcraft.room.shuffles.contains_key(&ids[2]), "local clearance propagates");
        assert!(world.fieldcraft.room.shuffles.contains_key(&ids[4]), "overlap starts a shuffle");
    }

    #[test]
    fn parked_tanks_that_overlap_move_apart_and_then_rest() {
        let (mut logic, ids) = parked_tanks(&[400., 403., 406., 409.]);
        logic.make_room();
        let sent = ids.iter().filter(|id| logic.objects.get(id).unwrap().ai_state() == AIState::Moving).count();
        assert!(sent >= 3,
            "{sent} sent, {} across", logic.objects.get(&ids[0]).unwrap().geometry_info().bounding_circle_radius());
    }

    fn hands(kinds: [KindOf; 2]) -> (GameLogic, [ObjectId; 2]) {
        let mut logic = GameLogic::new();
        logic.motion_rules = MotionRules::Enhanced;
        let ids = [0, 1].map(|i| {
            let mut hand = ThingTemplate::new(&format!("Hand{i}"));
            hand.add_kind_of(KindOf::Vehicle).add_kind_of(kinds[i]).set_health(100.);
            logic.templates.insert(format!("Hand{i}"), hand);
            let id = logic.create_object(&format!("Hand{i}"), Team::USA, Vec3::new(400. + 10. * i as f32, 0., 400.)).unwrap();
            logic.objects.get_mut(&id).unwrap().owner_player_id = Some(1);
            id
        });
        (logic, ids)
    }

    #[test]
    fn failed_searches_do_not_enlarge_the_arrival_radius_or_replace_an_exact_move() {
        let (mut world, [id, exact]) = hands([KindOf::Selectable; 2]);
        world.override_world_size(1000., 1000.);
        world.frame = 300;
        for actor in [id, exact] {
            let o = world.host_object_mut(actor).unwrap();
            o.set_ai_state(AIState::Moving, 1, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
            let destination = o.get_position() + Vec3::Z * 30.;
            o.requested_destination = Some(destination);
            o.is_exact_path = actor == exact;
            let bound = destination.xz();
            let stall = Stall {
                bound, tries: 4, route: o.path_timestamp, left: way_left(o, bound), since: 1,
            };
            world.fieldcraft.room.stalls.insert(actor, stall);
        }
        world.think_again();
        assert!(!world.fieldcraft.halt.contains(&id));
        assert_eq!(world.fieldcraft.room.stalls[&id].tries, 5);
        assert!(!world.fieldcraft.room.stalls.contains_key(&exact));
        assert!(world.objects[&exact].is_exact_path);
    }

    #[test]
    fn a_stalled_walker_can_accept_a_nearby_adjusted_post_on_the_same_side_of_a_wall() {
        let can_settle = |wall, assigned| {
            let mut world = GameLogic::new();
            world.motion_rules = MotionRules::Enhanced;
            world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
            let mut walker = ThingTemplate::new("AdjustedPost");
            walker.add_kind_of(KindOf::Infantry).set_health(100.);
            world.templates.insert("AdjustedPost".into(), walker);
            let at = Vec3::new(406., 0., 400.);
            let post = at + Vec3::X * 9.;
            let id = world.create_object("AdjustedPost", Team::USA, at).unwrap();
            let o = world.host_object_mut(id).unwrap();
            o.owner_player_id = Some(1);
            o.set_ai_state(AIState::Moving, 1, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
            o.requested_destination = Some(post);
            o.movement.set_path_coords(vec![at - Vec3::X * 24., at - Vec3::X * 4.]);
            o.movement.path_cursor = o.movement.path.cursor_at_ordinal(1);
            if assigned { world.share_berths(&[id]); }
            if wall {
                let grid = &mut world.pathfinding_system.grid;
                grid.set_cell_obstacle(grid.world_to_grid(post), false, false);
            }
            world.frame = 1;
            world.think_again();
            world.frame = 100;
            world.think_again();
            world.fieldcraft.halt.contains(&id)
        };
        assert!(can_settle(false, true));
        assert!(!can_settle(false, false));
        assert!(!can_settle(true, true));
    }

    #[test]
    fn a_second_squad_respects_only_current_friendly_arrivals() {
        let (mut world, [first, second]) = hands([KindOf::Selectable; 2]);
        let goal = Vec3::new(100., 0., 100.);
        for id in [first, second] {
            let unit = world.host_object_mut(id).unwrap();
            unit.set_ai_state(AIState::Moving, 1, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
            unit.requested_destination = Some(goal);
        }
        world.host_object_mut(second).unwrap().owner_player_id = Some(2);
        world.share_berths(&[first, second]);
        let arriving = |world: &GameLogic, owner| {
            let mut ids = Vec::new();
            world.include_incoming_group(&mut ids, owner, goal, 80.);
            ids
        };
        assert_eq!(arriving(&world, 1), vec![first]);
        assert_eq!(arriving(&world, 2), vec![second]);
        world.host_object_mut(first).unwrap().is_safe_path = true;
        assert!(arriving(&world, 1).is_empty(), "a safety detour owns its destination");
        world.host_object_mut(first).unwrap().is_safe_path = false;
        world.host_object_mut(first).unwrap().requested_destination = Some(Vec3::ZERO);
        assert!(arriving(&world, 1).is_empty(), "a previous order cannot reserve the site");
        world.host_object_mut(second).unwrap().health.current = 0.;
        assert!(arriving(&world, 2).is_empty());
    }

    #[test]
    fn a_completed_sidestep_returns_before_the_yield_timeout_and_a_new_order_cancels_it() {
        let (mut world, [id, _]) = hands([KindOf::Selectable; 2]);
        let post = Vec2::new(380., 400.);
        let unit = world.host_object_mut(id).unwrap();
        unit.movement.max_speed = 30.;
        unit.movement_yield.arm_move_away(ObjectId(99), Some(unit.get_position()), 300);
        world.fieldcraft.room.ask(id, post, 1);
        world.frame = 52;
        world.go_back();
        let unit = world.host_object(id).unwrap();
        assert_eq!(unit.movement.target_position.map(|p| p.xz()), Some(post));
        world.fieldcraft.room.assign([(id, Vec2::new(500., 100.))].into_iter());
        assert!(world.fieldcraft.room.errand(id).is_none());
    }

    #[test]
    fn returning_to_a_post_checks_only_live_traffic_on_the_same_layer() {
        use generals_sim::pathfinding::PathfindLayerEnum;
        let (mut world, ids) = parked_tanks(&[365., 400.]);
        let post = Vec2::splat(400.);
        world.fieldcraft.room.ask(ids[0], post, 1);
        world.frame = 25;
        world.go_back();
        assert!(world.objects[&ids[0]].movement.target_position.is_none());
        world.set_owned_pathfinder_layer(ids[1], PathfindLayerEnum::Bridge1 as u8);
        world.frame = 50;
        world.go_back();
        assert_eq!(world.objects[&ids[0]].movement.target_position.map(|p| p.xz()), Some(post));
    }

    #[test]
    fn a_lorry_on_its_run_is_not_held_up_by_colleagues() {
        let (mut logic, [lorry, dozer]) = hands([KindOf::Harvester, KindOf::Dozer]);
        let passes = |logic: &GameLogic| logic.objects.get(&dozer).unwrap().slips_past(logic.objects.get(&lorry).unwrap());
        assert!(!passes(&logic), "parked, each keeps his place");
        logic.set_ai_state_decision_aware_for_test(lorry, AIState::Gathering);
        logic.objects.get_mut(&lorry).unwrap().note_progress();
        assert!(passes(&logic));
        logic.objects.get_mut(&dozer).unwrap().owner_player_id = Some(2);
        assert!(!passes(&logic), "another side's are an obstacle");
    }

    #[test]
    fn a_lorry_passes_a_tank_only_after_waiting() {
        let (mut logic, [lorry, tank]) = hands([KindOf::Harvester, KindOf::Selectable]);
        logic.set_ai_state_decision_aware_for_test(lorry, AIState::ReturningResources);
        logic.objects.get_mut(&lorry).unwrap().note_progress();
        let passes = |logic: &GameLogic| logic.objects.get(&lorry).unwrap().slips_past(logic.objects.get(&tank).unwrap());
        assert!(!passes(&logic));
        logic.objects.get_mut(&lorry).unwrap().standstill.1 = 200;
        assert!(passes(&logic));
    }

    #[test]
    fn a_detour_counts_as_progress_and_a_dead_end_does_not() {
        let (logic, [lorry, _]) = hands([KindOf::Harvester, KindOf::Dozer]);
        let bound = Vec2::new(400., 600.);
        let route = |to: Vec3| crate::game_logic::PathRoute::from_coords(vec![Vec3::new(400., 0., 400.), Vec3::new(400., 0., 200.), Vec3::new(700., 0., 200.), to]);
        let left = |path, at| {
            let mut o = logic.objects.get(&lorry).unwrap().clone();
            o.movement.path = path;
            o.movement.path_cursor = o.movement.path.cursor_at_ordinal(1);
            o.set_position(at);
            way_left(&o, bound)
        };
        let whole = route(Vec3::new(400., 0., 600.));
        // Away from the goal, but on along the way.
        assert!(left(whole.clone(), Vec3::new(400., 0., 300.)) + 50. < left(whole.clone(), Vec3::new(400., 0., 400.)));
        let short = route(Vec3::new(700., 0., 500.));
        assert!(left(short, Vec3::new(400., 0., 400.)) > left(whole, Vec3::new(400., 0., 400.)));
    }
}
