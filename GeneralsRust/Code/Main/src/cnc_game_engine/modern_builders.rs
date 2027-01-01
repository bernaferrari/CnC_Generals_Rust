//! Optional local input on the completion event. C++ DozerAIUpdate.cpp:628
//! already sets an END dock. Respect any clear exit or subsequent human order.
use super::CnCGameEngine;
use crate::command_system::{CommandType, GameCommand};
use crate::game_logic::{AIState, ObjectId};
use crate::presentation_frame::{PresentationEvent, PresentationFrame, RenderableObject};
use glam::Vec3;

struct Footprint {
    center: Vec3,
    yaw: f32,
    half: Option<[f32; 2]>,
    radius: f32,
}

impl Footprint {
    fn clearance(&self, point: Vec3) -> f32 {
        let delta = point - self.center;
        let Some([a, b]) = self.half else {
            return delta.x.hypot(delta.z) - self.radius;
        };
        let local = glam::Quat::from_rotation_y(-self.yaw) * delta;
        let x = local.x.abs() - a;
        let z = local.z.abs() - b;
        x.max(0.).hypot(z.max(0.)) + x.max(z).min(0.)
    }

    fn parking(
        &self,
        from: Vec3,
        goal: Option<Vec3>,
        radius: f32,
        mut adjust: impl FnMut(&mut Vec3) -> bool,
    ) -> Option<Vec3> {
        let safe = radius + 10.;
        if self.clearance(from) >= safe || goal.is_some_and(|p| self.clearance(p) >= safe) {
            return None;
        }
        let away = Vec3::new(from.x - self.center.x, 0., from.z - self.center.z)
            .try_normalize()
            .unwrap_or(Vec3::X);
        let distance = (safe - self.clearance(from) + 20.).clamp(30., 100.);
        // Prefer backing out on the same side. Reject far-away snapped goals
        // and any adjustment that sends a builder through the completed site.
        for angle in [0., 0.65, -0.65, 1.15, -1.15] {
            let mut dest = from + (glam::Quat::from_rotation_y(angle) * away) * distance;
            if adjust(&mut dest)
                && dest.is_finite()
                && self.clearance(dest) >= safe
                && (dest - from).dot(away) > 0.
                && dest.distance(from) <= distance + 20.
            {
                return Some(dest);
            }
        }
        None
    }
}

impl CnCGameEngine {
    pub(super) fn clear_completed_builder_sites(&mut self, frame: &PresentationFrame) {
        if !self.modern_production_enabled()
            || !frame.local.is_alive
            || frame.captions.cinematic_letterbox
            || frame.timing.script_time_frozen
            || !self.host_effective_input_enabled()
        {
            return;
        }
        for event in &frame.events {
            let PresentationEvent::ConstructionComplete { id, .. } = event else {
                continue;
            };
            let Some(site) = frame.objects.iter().find(|o| o.id == *id) else {
                continue;
            };
            let Some((builder, destination)) = self.builder_parking(frame, site) else {
                continue;
            };
            let player_id = frame.local.player_id;
            let restore = &frame.selected;
            let switch = restore.as_slice() != [builder];
            if switch {
                self.host_admit_selection_command(player_id, vec![builder], false);
            }
            self.host_queue_command(GameCommand {
                command_type: CommandType::MoveTo {
                    destination,
                    waypoints: Vec::new(),
                },
                selected_units: vec![builder],
                player_id,
                command_id: 0,
                timestamp: game_engine::common::clock::wall_time(),
                modifier_keys: Default::default(),
            });
            if switch {
                self.host_admit_selection_command(player_id, restore.clone(), false);
            }
        }
    }

    fn builder_parking(
        &self,
        frame: &PresentationFrame,
        site: &RenderableObject,
    ) -> Option<(ObjectId, Vec3)> {
        if !site.is_structure
            || site.destroyed
            || site.construction.sold
            || site.construction.under_construction
            || !frame.is_owned_by_local(site)
        {
            return None;
        }
        let id = site.production.producer_id?;
        let builder = frame.objects.iter().find(|o| o.id == id)?;
        let actor = self.game_logic.host_object(id)?;
        if !frame.is_owned_by_local(builder)
            || !super::ui_commands::object_is_construct_builder(builder)
            || !actor.can_move()
            || actor.dozer_task_build_target().is_some()
            || actor.dozer_task_repair_target().is_some()
            || !matches!(actor.ai_state(), AIState::Idle | AIState::Moving)
            || builder.orders.attack_target.is_some()
            || builder.occupants.contained_by.is_some()
            || self.orders.planned_orders.points(id).next().is_some()
            || self
                .game_logic
                .command_queue
                .iter()
                .any(|c| c.selected_units.contains(&id))
        {
            return None;
        }
        let pad = Footprint {
            center: site.position,
            yaw: site.orientation,
            half: site.bounds.pick_box_half_extents,
            radius: site.bounds.selection_radius,
        };
        pad.parking(
            builder.position,
            builder.orders.move_destination.filter(|p| self.game_logic.vehicle_dock_clear(id, *p)),
            builder.bounds.selection_radius,
            |dest| self.game_logic.adjust_to_possible_destination(id, dest)
                && self.game_logic.vehicle_dock_clear(id, *dest),
        )
        .map(|dest| (id, dest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modern_builder_parking_respects_clear_end_dock_and_avoids_blocked_exit() {
        let pad = Footprint {
            center: Vec3::ZERO,
            yaw: std::f32::consts::FRAC_PI_2,
            half: Some([60., 30.]),
            radius: 70.,
        };
        let start = Vec3::new(32., 0., 0.);
        let clear = Vec3::new(75., 0., 0.);
        assert_eq!(pad.parking(start, Some(clear), 10., |_| panic!()), None);
        assert_eq!(pad.parking(clear, None, 10., |_| panic!()), None);
        let parked = pad
            .parking(start, Some(start), 10., |dest| dest.z > 0.)
            .unwrap();
        assert!(parked.z > 0. && pad.clearance(parked) >= 20.);
        assert_eq!(pad.parking(start, None, 10., |_| false), None);
    }
}
