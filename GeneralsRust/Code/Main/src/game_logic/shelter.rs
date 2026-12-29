//! New units that go straight inside. A rally point set on something people
//! can enter, a tunnel, a bunker or a house, means its inside: whoever comes
//! out of the factory walks there and enters. A tunnel leads to every other
//! one, so an army can gather underground and come up anywhere.
//!
//! Enhanced rules only.
use super::{AIState, GameLogic, KindOf, Object, ObjectId};
use glam::{Vec2, Vec3, Vec3Swizzles};

/// Somebody still on his way out of the factory door.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Bound {
    who: ObjectId,
    into: ObjectId,
    /// The step out of the door, then the place where he waits for room.
    /// Any other goal is a newer order.
    door: Vec3,
    waits: bool,
}

/// Whether `building` covers this point.
fn stands_on(building: &Object, point: Vec3) -> bool {
    let (to, ahead) = ((point - building.get_position()).xz(), building.thing().get_direction_vector().xz());
    let shape = building.geometry_info();
    to.dot(ahead).abs() <= shape.major_radius && to.perp_dot(ahead).abs() <= shape.minor_radius.max(1.)
}

impl GameLogic {
    /// The open ground in front of a factory whose door is still within its own
    /// walls. Whoever leaves goes out this way and then round the building,
    /// never through it.
    pub(crate) fn factory_gate(&self, factory: &Object) -> Option<Vec3> {
        let exit = factory.get_template().construction.production_exit_metadata.filter(|e| !e.is_supply_center())?;
        let cell = generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
        let [u, v, _] = exit.natural_rally_point_with_path_offset(cell);
        let (door, [x, y, _]) = (Vec2::new(u, v), exit.unit_create_point);
        let (major, minor, _) = self.structure_place_footprint(&factory.identity.template_name);
        let half = Vec2::new(major, minor) + Vec2::splat(cell);
        if !self.rules.motion_rules.enhanced() || door == Vec2::ZERO || (door.abs() / half).max_element() >= 1. { return None; }
        let ahead = (door - Vec2::new(x, y)).try_normalize().unwrap_or(door.normalize());
        let reach = |at: f32, dir: f32, half: f32| if dir.abs() < 0.01 { f32::MAX } else { (half * dir.signum() - at) / dir };
        let gate = door + ahead * reach(door.x, ahead.x, half.x).min(reach(door.y, ahead.y, half.y));
        Some(factory.thing().transform_point(Vec3::new(gate.x, 0., gate.y)))
    }

    /// Lay the rest of a soldier's route along the line that is drawn on the
    /// ground. False if there is none, as when it leads over a bridge.
    pub(super) fn walk_the_line(&mut self, who: ObjectId, from: Vec3, flag: Vec3) -> bool {
        use super::rally_route::{rounded, Route, SOLDIER};
        if !self.rules.motion_rules.enhanced() || from.xz().distance(flag.xz()) < 1. || !self.objects.get(&who).is_some_and(|o| o.is_kind_of(KindOf::Infantry)) { return false; }
        let Some(found) = Route::find(&self.pathfinding_system.grid, from.xz(), flag.xz(), SOLDIER).filter(|r| r.sound) else { return false };
        let mut line = vec![from.xz()];
        line.extend(found.bends);
        line.push(flag.xz());
        // He is sent to the first of them already.
        let points = rounded(&line).into_iter().skip(1).map(|p| Vec3::new(p.x, flag.y, p.y)).collect();
        let leg = self.route_for_points(points);
        if let Some(unit) = self.objects.get_mut(&who) { unit.movement.path.append_route(leg); }
        true
    }

    /// The building whose walls do not count when `unit` looks ahead along his
    /// route. On the way round his own factory they do, or he would cut
    /// straight through it.
    pub(super) fn walls_to_ignore(&self, unit: &Object) -> Option<u32> {
        let id = unit.motion.blocking.ignored_obstacle_id?;
        let round = self.rules.motion_rules.enhanced() && unit.movement.path.len() > 2
            && self.objects.get(&id).zip(unit.movement.path.last()).is_some_and(|(factory, end)| {
                factory.get_template().construction.production_exit_metadata.is_some() && !stands_on(factory, *end)
            });
        (!round).then_some(id.0)
    }

    /// Once out in the open, a unit goes round his factory like round any
    /// other building, however often his route is planned anew.
    pub(super) fn leave_factories_behind(&mut self, ids: &[ObjectId]) {
        for id in ids {
            let Some(unit) = self.objects.get(id).filter(|u| u.motion.blocking.ignored_obstacle_id.is_some()) else { continue };
            let grid = &self.pathfinding_system.grid;
            if self.walls_to_ignore(unit).is_some() || grid.is_static_blocked(grid.world_to_grid(unit.get_position())) { continue; }
            if let Some(unit) = self.objects.get_mut(id) { unit.motion.blocking.ignored_obstacle_id = None; }
        }
    }

    /// Whether what comes out of the buildings of `player` may gather inside,
    /// now or once it is finished.
    pub(crate) fn shelters(&self, player: u32, id: ObjectId) -> bool {
        self.rules.motion_rules.enhanced() && self.objects.get(&id).is_some_and(|o| {
            o.is_kind_of(KindOf::Structure) && o.can_contain() && !o.status.sold
                && (o.owner_player_id == Some(player)
                    || o.owner_player_id.is_none_or(|p| self.player_relationship(player, p)
                        == game_engine::common::game_common::Relationship::Neutral))
        })
    }

    /// What stands at a rally point and takes people in.
    pub(super) fn shelter_at(&self, factory: ObjectId, point: Vec3) -> Option<ObjectId> {
        let player = self.objects.get(&factory)?.owner_player_id?;
        let away = |id: &ObjectId| self.objects.get(id).map_or(f32::MAX, |o| o.get_position().xz().distance(point.xz()));
        self.partition_manager.ids_in_radius(point.x, point.z, 120.).into_iter().map(ObjectId)
            .filter(|id| *id != factory && self.shelters(player, *id))
            .filter(|id| self.objects.get(id).is_some_and(|o| stands_on(o, point)))
            .min_by(|a, b| away(a).total_cmp(&away(b)).then(a.0.cmp(&b.0)))
    }

    /// Remember where a new unit belongs, if it fits in there.
    pub(super) fn send_inside(&mut self, who: ObjectId, factory: ObjectId, point: Vec3, door: Vec3) -> bool {
        if !self.rules.motion_rules.enhanced() { return false; }
        let Some(into) = self.shelter_at(factory, point) else { return false };
        let fits = self.can_unit_enter_target_once_open(who, into);
        if !fits { return false; }
        self.logistics.field_operations.fieldcraft.inbound.push(Bound { who, into, door, waits: false });
        true
    }

    /// A normal arrival and an explicit Stop can both leave the unit idle
    /// without a destination. Only the accepted command cancels its rally.
    pub(super) fn cancel_shelter_rally(&mut self, who: ObjectId) {
        self.logistics.field_operations.fieldcraft.inbound.retain(|bound| bound.who != who);
    }

    /// Whether he could enter, never mind how full or how finished it is.
    fn can_unit_enter_target_once_open(&self, who: ObjectId, into: ObjectId) -> bool {
        let ready = self.objects.get(&into).is_some_and(|o| !o.status.under_construction);
        if ready { return self.can_unit_enter_normal_target_without_capacity(who, into); }
        self.objects.get(&who).is_some_and(|o| o.is_kind_of(KindOf::Infantry) || o.is_kind_of(KindOf::Vehicle) && !o.is_kind_of(KindOf::Aircraft))
    }

    /// Those who stand in front of the door go on to their shelter.
    pub(super) fn tick_shelters(&mut self) -> generals_sim::GameLogicResult<()> {
        if self.logistics.field_operations.fieldcraft.inbound.is_empty() { return Ok(()); }
        for bound in std::mem::take(&mut self.logistics.field_operations.fieldcraft.inbound) {
            let Some(unit) = self.objects.get(&bound.who) else { continue };
            if !unit.is_alive() || unit.is_contained() { continue; }
            let still = unit.motion.navigation.requested_destination.is_none_or(|to| to.xz().distance(bound.door.xz()) < 12.);
            let near = unit.get_position().xz().distance(bound.door.xz()) < if bound.waits { 40. } else { 6. };
            if matches!(unit.ai_state(), AIState::Moving) && still && !near {
                self.logistics.field_operations.fieldcraft.inbound.push(bound);
                continue;
            }
            // Somebody has already given him something else to do.
            if !still || !matches!(unit.ai_state(), AIState::Moving | AIState::Idle) { continue; }
            let Some(goal) = self.objects.get(&bound.into).map(|o| o.get_position()) else { continue };
            if self.can_unit_enter_normal_target(bound.who, bound.into) {
                self.unit_command_stop_moving_order_target(bound.who, Some(bound.into))?;
                self.path_approach_with_state_ignoring(bound.who, goal, AIState::Entering, Some(bound.into));
            } else if bound.waits {
                self.logistics.field_operations.fieldcraft.inbound.push(bound);
            } else {
                // Full or unfinished, so wait beside it.
                let door = self.adjust_factory_exit_destination(bound.who, goal).unwrap_or(goal);
                self.path_approach_with_state_ignoring(bound.who, door, AIState::Moving, None);
                if let Some(unit) = self.objects.get_mut(&bound.who) { unit.motion.navigation.requested_destination = Some(door); }
                self.logistics.field_operations.fieldcraft.inbound.push(Bound { door, waits: true, ..bound });
            }
        }
        Ok(())
    }
}
