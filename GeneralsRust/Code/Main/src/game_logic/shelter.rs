//! New units that go straight inside. A rally point set on something people
//! can enter, a tunnel, a bunker or a house, means its inside: whoever comes
//! out of the factory walks there and enters. A tunnel leads to every other
//! one, so an army can gather underground and come up anywhere.
//!
//! Enhanced rules only.
use super::{AIState, GameLogic, KindOf, ObjectId};
use glam::{Vec3, Vec3Swizzles};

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

impl GameLogic {
    /// Whether what comes out of the buildings of `player` may gather inside,
    /// now or once it is finished.
    pub(crate) fn shelters(&self, player: u32, id: ObjectId) -> bool {
        self.motion_rules.enhanced() && self.objects.get(&id).is_some_and(|o| {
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
            .filter(|id| self.objects.get(id).is_some_and(|o| {
                let (to, ahead) = ((point - o.get_position()).xz(), o.thing().get_direction_vector().xz());
                let shape = o.geometry_info();
                to.dot(ahead).abs() <= shape.major_radius && to.perp_dot(ahead).abs() <= shape.minor_radius.max(1.)
            }))
            .min_by(|a, b| away(a).total_cmp(&away(b)).then(a.0.cmp(&b.0)))
    }

    /// Remember where a new unit belongs, if it fits in there.
    pub(super) fn send_inside(&mut self, who: ObjectId, factory: ObjectId, point: Vec3, door: Vec3) -> bool {
        if !self.motion_rules.enhanced() { return false; }
        let Some(into) = self.shelter_at(factory, point) else { return false };
        let fits = self.can_unit_enter_target_once_open(who, into);
        if !fits { return false; }
        self.fieldcraft.inbound.push(Bound { who, into, door, waits: false });
        true
    }

    /// Whether he could enter, never mind how full or how finished it is.
    fn can_unit_enter_target_once_open(&self, who: ObjectId, into: ObjectId) -> bool {
        let ready = self.objects.get(&into).is_some_and(|o| !o.status.under_construction);
        if ready { return self.can_unit_enter_normal_target_without_capacity(who, into); }
        self.objects.get(&who).is_some_and(|o| o.is_kind_of(KindOf::Infantry) || o.is_kind_of(KindOf::Vehicle) && !o.is_kind_of(KindOf::Aircraft))
    }

    /// Those who stand in front of the door go on to their shelter.
    pub(super) fn tick_shelters(&mut self) -> generals_sim::GameLogicResult<()> {
        if self.fieldcraft.inbound.is_empty() { return Ok(()); }
        for bound in std::mem::take(&mut self.fieldcraft.inbound) {
            let Some(unit) = self.objects.get(&bound.who) else { continue };
            if !unit.is_alive() || unit.is_contained() { continue; }
            let still = unit.requested_destination.is_none_or(|to| to.xz().distance(bound.door.xz()) < 12.);
            let near = unit.get_position().xz().distance(bound.door.xz()) < if bound.waits { 40. } else { 6. };
            if matches!(unit.ai_state(), AIState::Moving) && still && !near {
                self.fieldcraft.inbound.push(bound);
                continue;
            }
            // Somebody has already given him something else to do.
            if !still || !matches!(unit.ai_state(), AIState::Moving | AIState::Idle) { continue; }
            let Some(goal) = self.objects.get(&bound.into).map(|o| o.get_position()) else { continue };
            if self.can_unit_enter_normal_target(bound.who, bound.into) {
                self.unit_command_stop_moving_order_target(bound.who, Some(bound.into))?;
                self.path_approach_with_state_ignoring(bound.who, goal, AIState::Entering, Some(bound.into));
            } else if bound.waits {
                self.fieldcraft.inbound.push(bound);
            } else {
                // Full or unfinished, so wait beside it.
                let door = self.adjust_factory_exit_destination(bound.who, goal).unwrap_or(goal);
                self.path_approach_with_state_ignoring(bound.who, door, AIState::Moving, None);
                if let Some(unit) = self.objects.get_mut(&bound.who) { unit.requested_destination = Some(door); }
                self.fieldcraft.inbound.push(Bound { door, waits: true, ..bound });
            }
        }
        Ok(())
    }
}
