//! Compute parking destinations without issuing commands during the solve.
use super::*;

const MAX_ROUNDS: usize = 60;
const MOVE_BUDGET: usize = 24;
const MOVE_TIMEOUT_FRAMES: u32 = 120;
const INITIAL_COOLDOWN_FRAMES: u32 = 450;
const CLEARANCE: f32 = 5.;

impl Shuffle {
    fn reserved(&self, now: u32) -> bool {
        self.to.is_some() || now < self.since + (INITIAL_COOLDOWN_FRAMES << self.tries.min(6))
    }
}

struct ParkedHull {
    id: ObjectId,
    at: Vec2,
    from: Vec2,
    radius: f32,
    layer: u8,
    fixed: bool,
    displaced: bool,
}

impl ParkedHull {
    fn observe(
        o: &Object,
        room: &ElbowRoom,
        shuffles: &BTreeMap<ObjectId, Shuffle>,
        now: u32,
    ) -> Option<Self> {
        if !o.is_kind_of(KindOf::Vehicle)
            || o.is_kind_of(KindOf::Aircraft)
            || o.is_kind_of(KindOf::Immobile)
            || !o.is_alive()
            || o.status.destroyed
            || o.contained_by.is_some()
            || o.is_disabled()
            || o.owner_player_id.is_none()
        {
            return None;
        }

        let shuffle = shuffles.get(&o.id);
        let from = o.get_position().xz();
        let bound = shuffle.and_then(|s| s.to);
        let parked = o.ai_state() == AIState::Idle
            && !room.errands.contains_key(&o.id)
            && !o.status.using_ability
            && o.physical_velocity().xz().length_squared() < 1.;
        (parked || bound.is_some()).then(|| Self {
            id: o.id,
            at: bound.unwrap_or(from),
            from,
            radius: o.geometry_info().bounding_circle_radius(),
            layer: o.pathfind_layer,
            displaced: false,
            fixed: room.in_rank(o)
                || shuffle.is_some_and(|s| s.reserved(now))
                || !o.can_move()
                || o.works_on().is_some(),
        })
    }

    /// Return whether the displacement needs another pass. A fixed neighbor
    /// can push a mobile hull but must never propagate a displacement.
    fn separate(hulls: &mut [Self], i: usize, j: usize) -> bool {
        let (a, b) = (&hulls[i], &hulls[j]);
        let apart = a.at - b.at;
        if a.fixed && b.fixed {
            return false;
        }
        let room = 0.8 * (a.radius + b.radius) - apart.length();
        // Only an overlap starts a shuffle. The extra clearance
        // follows displaced hulls, never a pileup in another base.
        let overlap = room > 1.;
        if room <= -CLEARANCE || (!overlap && !a.displaced && !b.displaced) {
            return false;
        }
        // A newly displaced neighbor may already have had its
        // turn this round. Fixed obstacles never pass the push on.
        let again = overlap || (!a.fixed && !a.displaced) || (!b.fixed && !b.displaced);
        let push = apart
            .try_normalize()
            .unwrap_or_else(|| Vec2::from_angle(a.id.0 as f32 * 2.4))
            * (room + CLEARANCE);
        let (mine, theirs) = match (a.fixed, b.fixed) {
            (true, _) => (0., 1.),
            (_, true) => (1., 0.),
            _ => (0.5, 0.5),
        };
        hulls[i].at += push * mine;
        hulls[j].at -= push * theirs;
        hulls[i].displaced = mine > 0.;
        hulls[j].displaced = theirs > 0.;

        again
    }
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
                let Some(&head) = self.heads.get(&(col, row, layer)) else {
                    continue;
                };
                let mut j = head;
                for _ in 0..Self::WINDOW {
                    pair(j);
                    j = self.previous[j];
                    if j == usize::MAX {
                        break;
                    }
                }
            }
        }
        self.previous[i] = self.heads.insert((x, y, layer), i).unwrap_or(usize::MAX);
    }

    /// A quiet first pass leaves nothing to sort or dispatch.
    fn solve(&mut self, hulls: &mut [ParkedHull]) -> bool {
        let reach = 2. * hulls.iter().map(|h| h.radius).fold(0., f32::max) + 6.;
        for round in 0..MAX_ROUNDS {
            self.reset(hulls.len());
            let mut again = false;
            for n in 0..hulls.len() {
                // Rotate the window to expose new neighbors in dense cells.
                let i = (n + round * Self::WINDOW) % hulls.len();
                self.visit(i, hulls[i].at / reach, hulls[i].layer, |j| {
                    again |= ParkedHull::separate(hulls, i, j);
                });
            }
            if !again {
                return round != 0;
            }
        }
        true
    }
}

impl GameLogic {
    fn expire_parking_moves(&mut self, shuffles: &mut BTreeMap<ObjectId, Shuffle>) {
        let now = self.frame;
        shuffles.retain(|&id, shuffle| {
            let Some(o) = self.objects.get(&id) else {
                return false;
            };
            if shuffle.to.is_none() && o.ai_state() != AIState::Idle {
                return false;
            }
            if shuffle.to.is_none() {
                return true;
            }
            let on_the_way = o.ai_state() == AIState::Moving
                && !reserved_leg(o)
                && o.requested_destination
                    .zip(shuffle.to)
                    .is_some_and(|(goal, to)| goal.xz().distance(to) < 12.);
            if on_the_way && now < shuffle.since + MOVE_TIMEOUT_FRAMES {
                return true;
            }
            if on_the_way {
                self.fieldcraft.halt.push(id);
            }
            *shuffle = Shuffle {
                to: None,
                since: now,
                tries: shuffle.tries,
            };
            true
        });
    }

    /// Move the most displaced hulls first so the outer row clears space.
    pub(in crate::game_logic) fn make_room(&mut self) {
        let now = self.frame;
        let mut shuffles = std::mem::take(&mut self.fieldcraft.room.shuffles);
        self.expire_parking_moves(&mut shuffles);
        let room = &self.fieldcraft.room;
        let mut hulls: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(_, o)| ParkedHull::observe(o, room, &shuffles, now))
            .collect();
        if hulls.iter().any(|h| !h.fixed) && ParkingGrid::default().solve(&mut hulls) {
            hulls.retain(|h| !h.fixed && h.at.distance_squared(h.from) > 6.);
            hulls.sort_unstable_by(|a, b| {
                b.at.distance_squared(b.from)
                    .total_cmp(&a.at.distance_squared(a.from))
                    .then(a.id.0.cmp(&b.id.0))
            });
            for hull in hulls.into_iter().take(MOVE_BUDGET) {
                let Some(o) = self.objects.get(&hull.id) else {
                    continue;
                };
                let to = Vec3::new(hull.at.x, o.get_position().y, hull.at.y);
                let grid = &self.pathfinding_system.grid;
                let cell = grid.world_to_grid(to);
                let open = grid.is_valid_pos(cell)
                    && grid.cell_passable_for(cell, o.ground_surfaces(), false);
                let goes = open && self.unit_command_script_move_to(hull.id, to);
                // Every further try waits twice as long: a crowd that has no more
                // room to give comes to rest anyway.
                let tries = shuffles.get(&hull.id).map_or(0, |s| s.tries + 1);
                shuffles.insert(
                    hull.id,
                    Shuffle {
                        to: goes.then_some(hull.at),
                        since: now,
                        tries,
                    },
                );
            }
        }
        self.fieldcraft.room.shuffles = shuffles;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            assert_eq!(
                work,
                (0..n).map(|i| i.min(ParkingGrid::WINDOW)).sum::<usize>()
            );
        }
    }

    #[test]
    fn parking_retries_back_off_from_the_last_attempt_and_cap_the_delay() {
        let mut shuffle = Shuffle {
            to: None,
            since: 50,
            tries: 0,
        };
        for (tries, delay) in [(0, 450), (1, 900), (6, 28800), (9, 28800)] {
            shuffle.tries = tries;
            assert!(shuffle.reserved(49 + delay));
            assert!(!shuffle.reserved(50 + delay));
        }
        shuffle.to = Some(Vec2::ZERO);
        assert!(shuffle.reserved(40000));
    }
}
