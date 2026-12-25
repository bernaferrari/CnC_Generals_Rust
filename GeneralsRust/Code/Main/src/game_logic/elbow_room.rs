//! Room to stand and room to pass. Parked vehicles never stay inside each
//! other, and nobody stands before an obstacle for good: whoever has got
//! nowhere for a while walks around it, or stops if he is as good as there.
//!
//! Enhanced rules only. Passing state, never saved.
use super::{AIState, GameLogic, KindOf, Object, ObjectId};
use generals_game_domain::math::PortableMath as _;
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::BTreeMap;

/// On the way to a place of its own, or done with that for now.
#[derive(Clone, Copy, Debug)]
struct Shuffle { to: Option<Vec2>, since: u32, tries: u32 }

/// Someone under way, and where he was when he last made progress.
#[derive(Clone, Copy, Debug)]
struct Stall { at: Vec2, since: u32, bound: Vec2, tries: u32 }

#[derive(Default)]
pub(super) struct ElbowRoom {
    shuffles: BTreeMap<ObjectId, Shuffle>,
    stalls: BTreeMap<ObjectId, Stall>,
}

fn surfaces(o: &Object) -> u32 {
    if o.locomotor_surfaces == 0 { generals_sim::pathfinding::SURFACE_GROUND } else { o.locomotor_surfaces }
}

impl GameLogic {
    /// Vehicles left standing against each other make room, all in one go: a
    /// single look gives every hull of the crowd its final place, and the ones
    /// with the longest way, on the outside, leave first. Whoever cannot get
    /// there stays where he is and is left in peace for a while.
    pub(super) fn make_room(&mut self) {
        struct Hull { id: ObjectId, at: Vec2, from: Vec2, radius: f32, fixed: bool }
        let now = self.frame;
        let mut shuffles = std::mem::take(&mut self.fieldcraft.room.shuffles);
        shuffles.retain(|&id, shuffle| {
            let Some(o) = self.objects.get(&id) else { return false };
            if shuffle.to.is_none() && o.ai_state() != AIState::Idle { return false; }
            if shuffle.to.is_none() { return true; }
            let on_the_way = o.ai_state() == AIState::Moving
                && o.last_command_source == super::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT;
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
            let parked = o.ai_state() == AIState::Idle && !o.status.using_ability && o.movement.velocity.xz().length_squared() < 1.;
            (parked || bound.is_some()).then(|| Hull {
                id: o.id, at: bound.unwrap_or(from), from, radius: o.geometry_info().bounding_circle_radius(),
                fixed: shuffle.is_some_and(|s| s.to.is_some() || now < s.since + (450 << s.tries.min(6))) || !o.can_move(),
            })
        }).collect();
        let reach = 2. * hulls.iter().map(|h| h.radius).fold(0., f32::max) + 6.;
        for round in 0..60 {
            hulls.sort_unstable_by(|a, b| a.at.x.total_cmp(&b.at.x).then(a.id.0.cmp(&b.id.0)));
            let mut worst = 0f32;
            for i in 0..hulls.len() {
                for j in i + 1..hulls.len() {
                    let (a, b) = (&hulls[i], &hulls[j]);
                    let apart = a.at - b.at;
                    // Pushed along since the sort, hence the margin.
                    if -apart.x > 1.5 * reach { break; }
                    if a.fixed && b.fixed { continue; }
                    let room = 0.8 * (a.radius + b.radius) - apart.length();
                    worst = worst.max(room);
                    // Once anyone moves, everyone in the crowd leaves a gap.
                    if room + 5. <= 0. { continue; }
                    let push = apart.try_normalize().unwrap_or_else(|| Vec2::from_angle(a.id.0 as f32 * 2.4)) * (room + 5.);
                    let (mine, theirs) = match (a.fixed, b.fixed) { (true, _) => (0., 1.), (_, true) => (1., 0.), _ => (0.5, 0.5) };
                    hulls[i].at += push * mine;
                    hulls[j].at -= push * theirs;
                }
            }
            if worst <= 1. {
                if round == 0 { hulls.clear(); }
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
            let open = grid.is_valid_pos(cell) && grid.cell_passable_for(cell, surfaces(o), false);
            let goes = open && self.unit_command_script_move_to(hull.id, to);
            // Every further try waits twice as long: a crowd that has no more
            // room to give comes to rest anyway.
            let tries = shuffles.get(&hull.id).map_or(0, |s| s.tries + 1);
            shuffles.insert(hull.id, Shuffle { to: goes.then_some(hull.at), since: now, tries });
        }
        self.fieldcraft.room.shuffles = shuffles;
    }

    /// Anybody on foot or on wheels who has not moved for two seconds tries
    /// the way around, left and right in turn and wider each time.
    pub(super) fn step_around(&mut self) {
        let now = self.frame;
        let last = std::mem::take(&mut self.fieldcraft.room.stalls);
        let mut stalls = BTreeMap::new();
        let mut stuck = Vec::new();
        for (_, o) in self.objects.awake() {
            if !(o.is_kind_of(KindOf::Infantry) || o.is_kind_of(KindOf::Vehicle)) || o.is_kind_of(KindOf::Aircraft)
                || o.ai_state() != AIState::Moving || !o.is_alive() || o.contained_by.is_some() || o.is_disabled()
                || o.waiting_for_path || o.owner_player_id.is_none() || o.unit_ai_runtime.linked_waypoint().is_some()
                || o.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
            {
                continue;
            }
            let Some(bound) = o.requested_destination.map(|p| p.xz()) else { continue };
            let at = o.get_position().xz();
            let mut stall = last.get(&o.id).copied().filter(|s| s.bound == bound)
                .unwrap_or(Stall { at, since: now, bound, tries: 0 });
            if stall.at.distance(at) > 6. { (stall.at, stall.since) = (at, now); }
            if now >= stall.since + 60 { stuck.push((o.id, stall, o.get_position())); }
            stalls.insert(o.id, stall);
        }
        stuck.sort_unstable_by_key(|(id, ..)| id.0);
        for (id, stall, at) in stuck.into_iter().take(12) {
            let ahead = stall.bound - at.xz();
            if ahead.length() < 30. + 15. * stall.tries as f32 {
                stalls.remove(&id);
                self.fieldcraft.halt.push(id);
                continue;
            }
            let Some(o) = self.objects.get(&id) else { continue };
            let side = ahead.normalize_or_zero().perp() * if (id.0 + stall.tries) % 2 == 0 { 1. } else { -1. };
            let wide = o.geometry_info().bounding_circle_radius() + 18. + 14. * stall.tries.min(5) as f32;
            let grid = &self.pathfinding_system.grid;
            let via = [side * wide, side * wide * 0.5, -side * wide].into_iter()
                .map(|out| at.xz() + out + ahead.normalize_or_zero() * 4.)
                .map(|p| Vec3::new(p.x, at.y, p.y))
                .find(|p| {
                    let cell = grid.world_to_grid(*p);
                    grid.is_valid_pos(cell) && grid.cell_passable_for(cell, surfaces(o), false)
                });
            let goal = Vec3::new(stall.bound.x, at.y, stall.bound.y);
            if let Some(via) = via { self.assign_unit_path(id, goal, &[via]); }
            // Another try only after this one had its time.
            stalls.insert(id, Stall { at: at.xz(), since: now + 30 * stall.tries.min(8), tries: stall.tries + 1, ..stall });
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
    fn parked_tanks_that_overlap_move_apart_and_then_rest() {
        let mut logic = GameLogic::new();
        logic.motion_rules = MotionRules::Enhanced;
        logic.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
        let mut tank = ThingTemplate::new("RoomTank");
        tank.add_kind_of(KindOf::Vehicle).add_kind_of(KindOf::Selectable).set_health(400.);
        logic.templates.insert("RoomTank".into(), tank);
        let ids: Vec<_> = (0..4).map(|i| logic.create_object("RoomTank", Team::USA, Vec3::new(400. + 3. * i as f32, 0., 400.)).unwrap()).collect();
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
        logic.make_room();
        let sent = ids.iter().filter(|id| logic.objects.get(id).unwrap().ai_state() == AIState::Moving).count();
        assert!(sent >= 3,
            "{sent} sent, {} across", logic.objects.get(&ids[0]).unwrap().geometry_info().bounding_circle_radius());
    }
}
