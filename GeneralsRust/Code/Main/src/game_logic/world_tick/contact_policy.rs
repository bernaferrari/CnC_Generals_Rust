//! Shared collision eligibility and travel responses. Geometry supplies
//! contact times. The existing partition callbacks own all consequences.
use super::super::*;
use crate::game_logic::host_topple::{crusher_can_topple, is_topple_capable_template};

pub(super) fn collidable(o: &Object, frame: u32) -> bool {
    !o.status.no_collisions
        && !o.is_kind_of(KindOf::NoCollide)
        && o.transit.contained_by.is_none()
        && frame >= o.motion.collision.ignore_collisions_until_frame
        && !o.fallen_trunk()
}

pub(super) fn solid_obstacle(other: &Object, frame: u32) -> bool {
    !other.status.destroyed
        && collidable(other, frame)
        && !other.is_kind_of(KindOf::Bridge)
        && other.is_alive()
}

impl GameLogic {
    // Weapons may target a bridge itself. The locomotor-only bridge
    // exception in solid_obstacle must not turn it into a projectile hole.
    pub(in crate::game_logic) fn projectile_pair(frame: u32, actor: &Object, other: &Object) -> bool {
        other.is_alive() && collidable(other, frame) && pair_allowed(actor, other)
    }
}

pub(super) fn solid_pair(o: &Object, other: &Object, frame: u32) -> bool {
    solid_obstacle(other, frame) && pair_allowed(o, other)
}

pub(super) fn pair_allowed(o: &Object, other: &Object) -> bool {
    o.id != other.id
        && o.motion.blocking.ignored_obstacle_id != Some(other.id)
        && other.motion.blocking.ignored_obstacle_id != Some(o.id)
        && !o.is_ignoring_collisions_with(other.id)
        && !other.is_ignoring_collisions_with(o.id)
        && !o.slips_past(other)
}

pub(super) fn mobile(o: &Object) -> bool {
    !o.is_kind_of(KindOf::Immobile)
        && (o.is_kind_of(KindOf::Aircraft)
            || o.is_kind_of(KindOf::Infantry)
            || o.is_kind_of(KindOf::Vehicle))
}

// Shared by anticipatory steering and passive separation. Only free
// aircraft can yield. Scripted approaches still reserve their own space.
pub(super) fn free_flight(o: &Object) -> bool {
    o.is_kind_of(KindOf::Aircraft)
        && o.is_alive()
        && !o.is_disabled()
        && !o.is_parachuting()
        && !o.is_kind_of(KindOf::Immobile)
        && o.aircraft.chinook_ai
            .as_ref()
            .is_none_or(|ai| ai.flight_status == generals_sim::chinook::ChinookFlightStatus::Flying)
        && !o.aircraft.jet_ai.taxi_to_takeoff
        && o.aircraft.jet_ai.rtb_landing_phase == 0
        && !o.aircraft.jet_ai.takeoff_in_progress
        && !o.aircraft.jet_ai.landing_in_progress
        && !o.motion.locomotor.precise_z_pos
        && o.motion.collision.allow_collide_force
        && o.get_position().y > o.motion.surface.ground_height + 0.05
}

pub(super) fn can_run_over(world: &GameLogic, a: &Object, b: &Object) -> bool {
    use game_engine::common::game_common::Relationship;
    a.can_crush_or_squish(b, false) && world.object_relationship(a, b) != Relationship::Allies
}

// Identify the physical body separately from its ability to steer. A
// disabled vehicle still occupies its lane and a reversing one still collides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroundRole {
    Walker,
    Vehicle,
}

/// Shoulder clearance shared by route steering and contact recovery.
pub(super) fn walker_radius(o: &Object) -> f32 {
    o.physics_collide_circle_radius().clamp(1.5, 3.0)
}

impl GroundRole {
    #[inline]
    pub(super) fn of(o: &Object) -> Option<Self> {
        if o.is_kind_of(KindOf::Immobile) || o.is_kind_of(KindOf::Aircraft) {
            return None;
        }
        if o.is_kind_of(KindOf::Vehicle) || o.road_chassis() {
            Some(Self::Vehicle)
        } else if matches!(o.motion.locomotor.loco_appearance, LocomotorAppearance::LegsTwo)
            && o.is_kind_of(KindOf::Infantry)
        {
            Some(Self::Walker)
        } else {
            None
        }
    }

    pub(super) fn active(o: &Object) -> Option<Self> {
        let role = Self::of(o)?;
        if (role == Self::Vehicle && !o.road_chassis())
            || o.motion.navigation.allow_invalid_position
            || o.is_parachuting()
            || !o.is_alive()
            || o.is_disabled()
            || o.is_physics_held()
        {
            return None;
        }
        Some(role)
    }
}

pub(super) fn separate_traffic(world: &GameLogic, a: &Object, b: &Object) -> bool {
    a.motion.pathfind_layer == b.motion.pathfind_layer && !can_run_over(world, a, b) && !can_run_over(world, b, a)
}

/// A hull never waits for a man in its way: he is the one who moves.
pub(super) fn shoulders_aside(o: &Object, other: &Object) -> bool {
    GroundRole::of(o) == Some(GroundRole::Vehicle) && GroundRole::of(other) == Some(GroundRole::Walker)
}

pub(super) enum ContactPhase {
    Approach,
    PastCenter,
}

pub(super) enum Response {
    Pass,
    Block,
    Touch(ContactPhase),
}

/// A grounded wreck outlives its crew. Combat no longer targets it, but
/// traffic still has to clear it. Use the same decision for sweep and contact.
pub(super) fn wreck_response(driver: &Object, wreck: &Object) -> Option<Response> {
    if !(wreck.is_kind_of(KindOf::Hulk)
        || (wreck.is_kind_of(KindOf::Vehicle) && !wreck.is_alive()))
        || wreck.is_kind_of(KindOf::Aircraft)
        || wreck.transit.contained_by.is_some()
        || driver.motion.pathfind_layer != wreck.motion.pathfind_layer
        || !pair_allowed(driver, wreck)
        || GroundRole::of(driver).is_none()
        || !driver.is_alive()
        || (wreck.get_position().y - wreck.motion.surface.ground_height).abs() > 1.5
    {
        return None;
    }
    if driver.fed_up() || wreck.active_body_ledger.front_crushed && wreck.active_body_ledger.back_crushed && wreck.status.no_collisions {
        return Some(Response::Pass);
    }
    let heavy = driver.motion.locomotor.loco_appearance == LocomotorAppearance::Treads
        || driver.motion.collision.crusher_level >= 2;
    if heavy && !driver.is_disabled() && !driver.status.no_collisions
        && (driver.get_position().y - driver.motion.surface.ground_height).abs() < 0.5
    {
        Some(Response::Touch(ContactPhase::Approach))
    } else {
        Some(Response::Block)
    }
}

pub(super) fn flatten_wreck(wreck: &mut Object) {
    wreck.active_body_ledger.front_crushed = true;
    wreck.active_body_ledger.back_crushed = true;
    wreck.retire_death_shell();
}

pub(super) fn tread_on_wreck(driver: &Object, wreck: &Object) -> bool {
    driver.movement.velocity.with_y(0.).length_squared() > 0.01
        && matches!(wreck_response(driver, wreck), Some(Response::Touch(_)))
        && super::collide_dispatch::host_geom_collides(driver, wreck).is_some()
}

pub(super) struct TravelRules {
    airborne: bool,
    airfield: bool,
    fast: bool,
    ground: Option<GroundRole>,
    overrun: bool,
}

impl TravelRules {
    pub(super) fn new(
        o: &Object,
        airborne: bool,
        airfield: bool,
        fast: bool,
        ground: Option<GroundRole>,
    ) -> Self {
        let overrun = fast
            && !airborne
            && o.is_kind_of(KindOf::Vehicle)
            && !o.is_kind_of(KindOf::Aircraft)
            && o.is_alive()
            && o.motion.collision.crusher_level > 0
            && !o.status.disabled_unmanned
            && !o.is_disabled();
        Self {
            airborne,
            airfield,
            fast,
            ground,
            overrun,
        }
    }

    fn traffic(&self, other: &Object) -> bool {
        if self.fast && mobile(other) {
            return true;
        }
        // Walking formations use local separation. A mixed pair must also
        // sweep at walking speed, even if the other body never takes a step.
        match self.ground {
            None => false,
            Some(GroundRole::Walker) => GroundRole::of(other) == Some(GroundRole::Vehicle),
            Some(GroundRole::Vehicle) => GroundRole::of(other).is_some(),
        }
    }

    // Cull ordinary scenery before constructing its oriented hull.
    pub(super) fn candidate(&self, other: &Object) -> bool {
        self.overrun
            || other.is_kind_of(KindOf::Structure)
            || self.traffic(other)
            || self.flight(other)
    }

    fn flight(&self, other: &Object) -> bool {
        (self.airborne || self.airfield)
            && other.is_kind_of(KindOf::Aircraft)
            && (self.airfield || other.is_above_terrain())
    }

    pub(super) fn response(&self, world: &GameLogic, o: &Object, other: &Object) -> Response {
        if other.is_kind_of(KindOf::Structure) || self.flight(other) {
            return Response::Block;
        }
        if o.motion.pathfind_layer != other.motion.pathfind_layer {
            return Response::Pass;
        }
        if self.overrun && GroundRole::of(other) == Some(GroundRole::Walker) && world.may_ram(o, other) {
            return Response::Pass;
        }
        if self.overrun {
            let topple = crusher_can_topple(o.motion.collision.crusher_level)
                && other.display.collapse.topple_data.as_ref().map_or_else(
                    || other.plays(crate::game_logic::Role::Topples),
                    |data| data.is_able_to_be_toppled(),
                );
            if topple {
                return Response::Touch(ContactPhase::Approach);
            }
            if can_run_over(world, o, other) {
                return Response::Touch(if other.motion.collision.has_squish_collide && !other.is_kind_of(KindOf::Vehicle) {
                    ContactPhase::Approach
                } else {
                    ContactPhase::PastCenter
                });
            }
        }
        if !self.fast && world.rules.motion_rules.enhanced() && shoulders_aside(o, other) {
            return Response::Pass;
        }
        // A light chassis cannot drive through a parked heavy just
        // because the heavy could crush it if their roles were reversed.
        // At ordinary speeds the contact pass delivers the actual damage.
        if self.traffic(other) && !can_run_over(world, o, other) {
            Response::Block
        } else {
            Response::Pass
        }
    }
}
