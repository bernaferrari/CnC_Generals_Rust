//! Local exchanges between matching members of the same formation.
//! Evaluate the whole batch before installing any new paths.
use super::*;

const MAX_EXCHANGES: usize = 12;
// Coincident spawns may have no profitable trades. Bound the search even
// when the exchange budget is never spent.
const CANDIDATES_PER_CELL: usize = 64;

struct Member {
    id: ObjectId,
    at: Vec2,
    berth: Berth,
    size: f32,
    infantry: bool,
    parked: bool,
    layer: u8,
}

enum Participation {
    Release,
    KeepPost,
    CanTrade(Member),
}

impl Berth {
    fn participation(&mut self, o: &Object, room: &ElbowRoom) -> Participation {
        if !o.is_alive()
            || o.transit.contained_by.is_some()
            || (o.ai_state() == AIState::Moving && reserved_leg(o))
        {
            return Participation::Release;
        }
        let at = o.get_position().xz();
        let infantry = o.is_kind_of(KindOf::Infantry);
        let size = if infantry {
            5.
        } else {
            o.geometry_info().bounding_circle_radius()
        };
        let post_radius = 2.5 * size;
        let parked = match o.ai_state() {
            AIState::Moving if o.motion.movement_yield.is_moving_away() => return Participation::KeepPost,
            AIState::Idle if !infantry && o.motion.movement_yield.is_moving_away() => {
                return Participation::KeepPost;
            }
            AIState::Moving
                if o.motion.navigation.requested_destination
                    .is_some_and(|to| to.xz().distance(self.at) < 2.) =>
            {
                false
            }
            // The sidestep can be longer than the parking radius. Its timer
            // may expire while the return lane is still occupied.
            AIState::Idle
                if room
                    .errand(o.id)
                    .is_some_and(|e| e.post.distance(self.at) < post_radius) =>
            {
                return Participation::KeepPost;
            }
            AIState::Idle if at.distance(self.at) < post_radius => true,
            _ => return Participation::Release,
        };

        // Both partners must be able to accept a move. A temporarily
        // disabled or deployed member still owns its current post.
        if !o.can_move() {
            return Participation::KeepPost;
        }
        let slow = o.physical_velocity().xz().length() < 0.35 * o.effective_max_speed();
        self.slow = if !parked && slow && !o.motion.navigation.waiting_for_path {
            (self.slow + 1).min(40)
        } else {
            0
        };
        Participation::CanTrade(Member {
            id: o.id,
            at,
            berth: *self,
            size,
            infantry,
            parked,
            layer: o.motion.pathfind_layer,
        })
    }
}

impl Member {
    fn reach(&self) -> f32 {
        3.2 * self.size
    }

    fn compatible(&self, other: &Self, world: &GameLogic) -> bool {
        // A common footprint does not imply a common role. Keep different
        // vehicle types in their original lines, even after a capture.
        other.infantry == self.infantry
            && other.layer == self.layer
            && (other.size - self.size).abs() < 0.05 * self.size
            && other.at.distance(self.at) < self.reach()
            && world.objects[&self.id].owner_player_id == world.objects[&other.id].owner_player_id
            && world.objects[&self.id].identity.template_name == world.objects[&other.id].identity.template_name
    }

    /// A parked unit only gives up its post when it blocks a slow unit
    /// and is closer to the destination. Otherwise both units must save
    /// enough travel to justify installing two new paths.
    fn gain(&self, other: &Self, remaining: f32) -> Option<f32> {
        let before = remaining
            + if other.parked {
                0.
            } else {
                other.at.distance(other.berth.at)
            };
        let after = self.at.distance(other.berth.at) + other.at.distance(self.berth.at);
        let (bonus, minimum) = if other.parked {
            let offset = other.at - self.at;
            let blocking = self.berth.slow >= 2
                && other.at.distance(self.berth.at) + 0.3 * self.size < remaining
                && offset.dot(self.berth.at - self.at)
                    > 0.6 * other.at.distance(self.at) * remaining;
            if !blocking {
                return None;
            }
            (0.7 * self.size, 0.)
        } else {
            (0., 3. * self.size)
        };
        let gain = before - after + bonus;
        (gain > minimum).then_some(gain)
    }

    fn candidates<'a>(&self, grid: &'a NeighborGrid<u32>) -> impl Iterator<Item = usize> + 'a {
        grid.nearby(self.at, self.berth.order, CANDIDATES_PER_CELL)
    }

    fn partner(
        &self,
        members: &[Self],
        world: &GameLogic,
        grid: &NeighborGrid<u32>,
    ) -> Option<usize> {
        let remaining = self.at.distance(self.berth.at);
        self.candidates(grid)
            .filter_map(|i| {
                let other = &members[i];
                if self.id == other.id || !self.compatible(other, world) {
                    return None;
                }
                Some((self.gain(other, remaining)?, i))
            })
            // Ties follow the stable order of the members, independent of cell order.
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)))
            .map(|(_, i)| i)
    }
}

/// Only destinations change during the pass. Rotate the insertion order
/// so a dense cell does not keep offering the same subset of partners.
fn trade_grid(members: &[Member], frame: u32) -> NeighborGrid<u32> {
    let mut grid = NeighborGrid::default();
    grid.reset(
        members.len(),
        members.iter().map(Member::reach).fold(1., f32::max),
    );
    let start = frame as usize % members.len().max(1);
    for i in (start..members.len()).chain(0..start) {
        let member = &members[i];
        grid.insert(i, member.at, member.berth.order);
    }
    grid
}

fn plan_exchanges(world: &GameLogic, members: &mut [Member]) -> Vec<usize> {
    if members.iter().all(|m| m.parked) {
        return Vec::new();
    }
    members.sort_unstable_by(|a, b| {
        a.berth
            .order
            .cmp(&b.berth.order)
            .then_with(|| a.at.x.total_cmp(&b.at.x))
            .then(a.id.0.cmp(&b.id.0))
    });
    let grid = trade_grid(members, world.timing.frame);
    let mut changed = Vec::new();
    for i in 0..members.len() {
        if changed.len() >= 2 * MAX_EXCHANGES {
            break;
        }
        if members[i].parked {
            continue;
        }
        let Some(k) = members[i].partner(members, world, &grid) else {
            continue;
        };
        let (a, b) = (members[i].berth.at, members[k].berth.at);
        (members[i].berth.at, members[k].berth.at) = (b, a);
        members[i].berth.slow = 0;
        members[k].berth.slow = 0;
        members[k].parked = false;
        changed.extend([i, k]);
    }
    // An exchange can enable a later exchange. Install only the final
    // destination of each member, in stable search order.
    changed.sort_unstable();
    changed.dedup();
    changed
}

impl GameLogic {
    pub(in crate::game_logic) fn trade_places(&mut self) {
        if self.logistics.field_operations.fieldcraft.room.berths.is_empty() {
            return;
        }
        let mut berths = std::mem::take(&mut self.logistics.field_operations.fieldcraft.room.berths);
        let mut members = Vec::new();
        berths.retain(|&id, berth| {
            let Some(o) = self.objects.get(&id) else {
                return false;
            };
            match berth.participation(o, &self.logistics.field_operations.fieldcraft.room) {
                Participation::Release => false,
                Participation::KeepPost => true,
                Participation::CanTrade(member) => {
                    members.push(member);
                    true
                }
            }
        });
        for index in plan_exchanges(self, &mut members) {
            let member = &members[index];
            let id = member.id;
            let Some(height) = self.objects.get(&id).map(|o| o.get_position().y) else {
                continue;
            };
            berths.insert(id, member.berth);
            let to = Vec3::new(member.berth.at.x, height, member.berth.at.y);
            let to = to.with_y(self.terrain_ground_height_at(to).unwrap_or(height));
            if self.assign_player_move_path(id, to, &[]) {
                let now = self.timing.frame;
                if let Some(o) = self.objects.get_mut(&id) {
                    o.set_ai_state(
                        AIState::Moving,
                        now,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                }
                self.logistics.field_operations.fieldcraft.room.stalls.remove(&id);
                self.logistics.field_operations.fieldcraft.room.errands.remove(&id);
            }
        }
        self.logistics.field_operations.fieldcraft.room.berths = berths;
    }
}

#[test]
fn coincident_movers_have_a_bounded_rotating_partner_window() {
    let members: Vec<_> = (1..=2000)
        .map(|i| Member {
            id: ObjectId(i),
            at: Vec2::ZERO,
            size: 12.,
            berth: Berth {
                order: 1,
                at: Vec2::X,
                mass: true,
                slow: 0,
            },
            parked: false,
            infantry: false,
            layer: 0,
        })
        .collect();
    let window = |frame| {
        let grid = trade_grid(&members, frame);
        members[0].candidates(&grid).collect::<Vec<_>>()
    };
    let first = window(6);
    let next = window(14);
    assert_eq!(first.len(), CANDIDATES_PER_CELL);
    assert_eq!(next.len(), CANDIDATES_PER_CELL);
    assert!(next.iter().any(|i| !first.contains(i)));
}
