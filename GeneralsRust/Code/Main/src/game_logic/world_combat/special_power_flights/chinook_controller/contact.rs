//! Contact layer: where the Chinook touches the ground and its contain dock.
//!
//! - Landing entry (`ChinookTakeoffOrLandingState::onEnter`, ChinookAIUpdate.cpp:207-269):
//!   scrub drift, NORMAL locomotor set, precise Z, then reserve a landing site.
//! - Enhanced landing rechecks of the reserved point and the hover hold while
//!   every site is occupied.
//! - Landed evacuation (`ChinookEvacuateState::onEnter`): the contain domain
//!   removes riders, and the phase machine commits only on an empty cabin.

use super::*;
use generals_sim::chinook::{
    ARRIVAL_DISTANCE_SQUARED, ChinookAi, ChinookEvacuation, ChinookFlightEntry, ChinookFlightStatus,
};

/// A hover order keeps the controller active but cannot complete landing or
/// unload passengers while all sites are occupied (Enhanced only).
pub(super) fn holding_for_pad(enhanced: bool, ai: &ChinookAi) -> bool {
    enhanced && !ai.pad_search_applied && ai.flight_status == ChinookFlightStatus::Landing
}

/// Enhanced recheck schedule for a reserved landing point: staggered across
/// half a second by owner id, and always once the cabin is over the point.
pub(super) fn landing_recheck_due(ai: &ChinookAi, frame: u32, owner: ObjectId) -> bool {
    let period = generals_sim::time::LOGIC_HZ / 2;
    let close = ai.pad_search_applied
        && Vec3::from_array(ai.pos).distance_squared(Vec3::from_array(ai.dest))
            <= ARRIVAL_DISTANCE_SQUARED;
    close || frame % period == owner.0 % period
}

impl GameLogic {
    /// Landing-entry contact setup, then the initial landing-site search.
    pub(super) fn begin_chinook_landing_contact(
        &mut self,
        id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = self.objects.get_mut(&id) else {
            return Ok(());
        };
        // Scrub drift and choose NORMAL before searching. The locomotor alone
        // performs movement; entry contributes only properties and a goal.
        object.scrub_velocity_2d(0.0);
        if let Some(locomotors) = self.rules.combat_rules.locomotor_definitions.receiving() {
            use crate::game_logic::host_upgrade_module::{
                HostLocomotorSetKind, apply_locomotor_set_kind_for_surfaces_in,
            };
            let _ = apply_locomotor_set_kind_for_surfaces_in(
                object,
                HostLocomotorSetKind::Normal,
                0,
                Some(locomotors),
            );
        }
        object.set_precise_z_and_ultra_accurate(true);
        self.choose_landing_site(id, None)
    }

    /// Recheck the reserved point, not a new point under the moving cabin.
    /// Stagger searches across half a second and always check before
    /// touchdown, including after reloading mid-approach.
    pub(super) fn recheck_chinook_landing_site(
        &mut self,
        id: ObjectId,
        was_landing: bool,
        entry: ChinookFlightEntry,
    ) -> generals_sim::GameLogicResult<()> {
        if self.rules.motion_rules.enhanced()
            && was_landing
            && entry == ChinookFlightEntry::None
            && let Some(ai) = self.objects.get(&id).and_then(|o| o.aircraft.chinook_ai.as_ref())
            && ai.flight_status == ChinookFlightStatus::Landing
            && landing_recheck_due(ai, self.timing.frame, id)
        {
            let [x, z, y] = ai.dest;
            self.choose_landing_site(id, Some(Vec3::new(x, y, z)))?;
        }
        Ok(())
    }

    /// OnRemoving may access the owner and passengers. Never hold an Object
    /// borrow while invoking the immediate contain-domain action.
    pub(super) fn complete_chinook_evacuation_contact(
        &mut self,
        id: ObjectId,
        effect: ChinookEvacuation,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.evacuate_chinook_flight_with_effects(id, effects)?
            && let Some(obj) = self.objects.get_mut(&id)
        {
            let p = obj.get_position();
            let remaining = obj.contained_unit_ids().len() as u32;
            if let Some(ai) = obj.aircraft.chinook_ai.as_mut() {
                ai.pos = [p.x, p.z, p.y];
                let _ = ai.complete_evacuation(effect, remaining);
            }
        }
        Ok(())
    }

    /// ChinookAIUpdate.cpp:1072-1086 lands for waiting riders. An approach
    /// goal from a rider ordered into this aircraft must not make it divert
    /// at every Enhanced recheck. The initial search still avoids that goal.
    fn shares_chinook_landing(
        &self,
        aircraft: ObjectId,
        goal_owner: ObjectId,
        rechecking: bool,
    ) -> bool {
        aircraft == goal_owner
            || (rechecking
                && self.objects.get(&goal_owner).is_some_and(|unit| {
                    unit.ai_state() == AIState::Entering
                        && unit.targeting.target == Some(aircraft)
                }))
    }

    // Retrying a full pad must not replay entry callbacks or consume another
    // random ring angle. The grid spiral is deterministic around the hover.
    fn choose_landing_site(
        &mut self,
        id: ObjectId,
        recheck: Option<Vec3>,
    ) -> generals_sim::GameLogicResult<()> {
        let object = &self.objects[&id];
        let from = object.get_position();
        let fallback_ground = object.motion.surface.ground_height;
        let radius = object.geometry_info().bounding_circle_radius();

        let landing_surface = |pos: Vec3| {
            let view = crate::game_logic::game_logic::FlightTerrainView {
                grid: &self.pathfinding_system.grid,
                logical: Some(self.services.world_services.terrain().as_ref()),
                terrain: self.battle.terrain.as_ref(),
            };
            let ground = view.raw_ground(pos, fallback_ground);
            view.support_below(pos, ground, true)
        };
        let enhanced = self.rules.motion_rules.enhanced();
        // A reservation is already in world coordinates. Only initial planning
        // needs the support under the cabin and the authored search.
        let (seed, found) = match recheck {
            Some(site) => (site, Some(site)),
            None => {
                let seed = from.with_y(landing_surface(from).1);
                (seed, self.find_owned_chinook_landing_position(seed, radius)?)
            }
        };
        let selected = if let Some(found) = found.or(enhanced.then_some(seed)) {
            let ground_owner = self.services.world_services.terrain();
            let ground = crate::read_or_recover(ground_owner);
            let source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            if enhanced {
                self.pathfinding_system.adjust_landing_where(
                    |goal| self.shares_chinook_landing(id, goal, recheck.is_some()),
                    from,
                    found,
                    radius,
                    &source,
                    self.landing_clearance(object),
                )
            } else {
                Some(
                    self.pathfinding_system
                        .adjust_to_landing_destination_radius(from, found, radius, &source),
                )
            }
        } else {
            Some(seed)
        };
        // Preserve the current flight layer and altitude until a site opens.
        let dest = if let Some(mut dest) = selected {
            let (layer, height) = landing_surface(Vec3::new(dest.x, from.y, dest.z));
            dest.y = height;
            self.set_owned_pathfinder_layer(id, layer);
            dest
        } else {
            from
        };
        if let Some(object) = self.objects.get_mut(&id) {
            if let Some(ai) = object.aircraft.chinook_ai.as_mut() {
                ai.pad_search_applied = selected.is_some();
                ai.dest = [dest.x, dest.z, dest.y];
            }
            object.set_locomotor_goal_position_explicit(dest);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn landing_ai() -> ChinookAi {
        let mut ai = ChinookAi::new_combat([0.0, 0.0, 60.0]);
        ai.wanting_enter_or_exit = true;
        ai.tick_idle_auto_land();
        ai
    }

    #[test]
    fn hover_holds_only_in_enhanced_without_a_site() {
        let mut ai = landing_ai();
        ai.pad_search_applied = false;
        assert!(holding_for_pad(true, &ai));
        assert!(!holding_for_pad(false, &ai));
        ai.pad_search_applied = true;
        assert!(!holding_for_pad(true, &ai));
        ai.flight_status = ChinookFlightStatus::Flying;
        ai.pad_search_applied = false;
        assert!(!holding_for_pad(true, &ai));
    }

    #[test]
    fn recheck_is_staggered_by_owner_until_over_the_site() {
        let mut ai = landing_ai();
        ai.pad_search_applied = true;
        let owner = ObjectId(7);
        let period = generals_sim::time::LOGIC_HZ / 2;
        // Far above the reserved point: only the owner's stagger slot rechecks.
        let due: Vec<u32> = (0..period)
            .filter(|f| landing_recheck_due(&ai, *f, owner))
            .collect();
        assert_eq!(due, vec![7 % period]);
        // Over the reserved point: always recheck before touchdown.
        ai.pos = ai.dest;
        assert!((0..period).all(|f| landing_recheck_due(&ai, f, owner)));
        // Without an applied site, proximity alone does not force a recheck.
        ai.pad_search_applied = false;
        assert!(!landing_recheck_due(&ai, 8, owner));
    }
}
