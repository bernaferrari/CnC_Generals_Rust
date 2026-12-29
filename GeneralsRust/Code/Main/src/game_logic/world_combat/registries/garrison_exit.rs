use super::*;
use crate::game_logic::ActorHandle;
use glam::Vec3;

/// Snapshot the building once for a burst. Side exits vary by the original
/// roster index even if earlier riders disappear during callbacks.
pub(super) enum GarrisonDoor {
    Side {
        origin: Vec3,
        yaw: f32,
        major: f32,
        minor: f32,
        disposition: u8,
    },
    Burst {
        start: Option<Vec3>,
        end: Vec3,
        yaw: f32,
    },
}

pub(super) struct ExitPath {
    start: Option<Vec3>,
    pub(super) end: Vec3,
    yaw: f32,
    pub(super) side: bool,
}

impl GarrisonDoor {
    pub(super) fn path(&self, rider: ObjectId, index: usize, frame: u32) -> ExitPath {
        match *self {
            Self::Side {
                origin,
                yaw,
                major,
                minor,
                disposition,
            } => {
                let seed = rider.0.wrapping_add(index as u32).wrapping_add(frame);
                let (start, end) =
                    garrison_evac_side_points(origin, yaw, major, minor, disposition, seed);
                ExitPath {
                    start: Some(start),
                    end,
                    yaw,
                    side: true,
                }
            }
            Self::Burst { start, end, yaw } => ExitPath {
                start,
                end,
                yaw,
                side: false,
            },
        }
    }
}

impl GameLogic {
    /// C++ GarrisonContain::onRemoving Patch 1.01 — Fire Base (non-enclosing)
    /// occupants snap host Y (C++ Z) to ground so they do not leave at STATION
    /// bone altitude. Terrain sample wins; else the container's ground Y.
    pub(in crate::game_logic) fn snap_garrison_exit_occupant_to_ground(
        &mut self,
        unit_id: ObjectId,
        container_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(pos) = self.objects.get(&unit_id).map(|p| p.get_position()) else {
            return;
        };
        let Some(ground_y) = self
            .terrain_height_at(pos)
            .or_else(|| self.objects.get(&container_id).map(|c| c.get_position().y))
        else {
            return;
        };
        self.set_registered_object_position_with_effects(
            unit_id,
            pos.with_y(ground_y),
            self.timing.frame,
            presentation_effects,
        );
    }

    /// C++ GarrisonContain::exitObjectViaDoor — EVAC_TO_LEFT / RIGHT / BURST.
    /// Occupant should already be removed from the container roster.
    pub fn garrison_exit_occupant_via_door(
        &mut self,
        unit_id: ObjectId,
        container_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.garrison_exit_occupant_via_door_with_effects(
            unit_id,
            container_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn garrison_exit_occupant_via_door_with_effects(
        &mut self,
        unit_id: ObjectId,
        container_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(container) = self.objects.get(&container_id) else {
            return Ok(false);
        };
        if !container.is_garrison_contain() {
            return Ok(false);
        }
        let (Some(carrier), Some(rider)) = (
            self.objects.handle(container_id),
            self.objects.handle(unit_id),
        ) else {
            return Ok(false);
        };
        let door = self.garrison_door(container);
        let mut path = door.path(unit_id, 0, self.timing.frame);
        self.release_enclosed_object(unit_id);
        let Some(unit) = self.objects.resolve_mut(&rider) else {
            return Ok(false);
        };
        unit.targeting.target = None;
        if !self.place_garrison_rider(&rider, &carrier, &path, presentation_effects) {
            return Ok(false);
        }
        if path.side {
            let _ = self.adjust_to_possible_destination(unit_id, &mut path.end);
        }
        if !self.walk_garrison_path(unit_id, path.end, presentation_effects) {
            return Ok(false);
        }
        self.register_garrison_exit_path(unit_id);
        // C++ GarrisonContain::onRemoving setSafeOcclusionFrame(frame + OcclusionDelay).
        if let Some(p) = self.objects.get_mut(&unit_id) {
            p.stamp_safe_occlusion_frame(self.timing.frame);
        }

        // set_destination → move_to already records the goal.
        // C++ GarrisonContain::exitObjectViaDoor ends in recalcApparentControllingPlayer.
        self.recalc_garrison_apparent_controller_with_effects(container_id, presentation_effects)?;
        Ok(true)
    }

    pub(super) fn garrison_door(
        &self,
        container: &crate::game_logic::object::Object,
    ) -> GarrisonDoor {
        let geometry = container.geometry_info();
        let radius = |value: f32| {
            if geometry.authored {
                value.max(1.0)
            } else {
                20.0
            }
        };
        let major = radius(geometry.major_radius);
        let yaw = container.get_orientation();
        let origin = container.get_position();
        let disposition = container.garrison_evac_disposition();
        if matches!(disposition, 1 | 2) {
            return GarrisonDoor::Side {
                origin,
                yaw,
                major,
                minor: radius(geometry.minor_radius),
                disposition,
            };
        }
        let enclosing = container.is_enclosing_garrison_container();
        let grid = &self.pathfinding_system.grid;
        let mut start = garrison_evac_cliff_start(origin, yaw, major, grid);
        if enclosing && let Some(height) = self.terrain_height_at(start) {
            start.y = height;
        }
        let owner = self.services.world_services.terrain();
        let loan = crate::read_or_recover(owner);
        let ground = PathfindingGround::for_terrain(
            loan.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            grid,
        );
        let end = garrison_evac_burst_end(start, major, grid, &ground);
        // Non-enclosing burst exits retain the rider's station position.
        GarrisonDoor::Burst {
            start: enclosing.then_some(start),
            end,
            yaw,
        }
    }

    pub(super) fn place_garrison_rider(
        &mut self,
        rider: &ActorHandle,
        carrier: &ActorHandle,
        path: &ExitPath,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        if let Some(start) = path.start
            && (!self.set_owned_object_position_with_effects(
                rider.id(),
                start,
                self.timing.frame,
                effects,
            ) || self.objects.resolve(carrier).is_none())
        {
            return false;
        }
        let Some(unit) = self.objects.resolve_mut(rider) else {
            return false;
        };
        unit.set_orientation_with_partition_owner(path.yaw, &mut self.partition_manager);
        true
    }

    pub(super) fn walk_garrison_path(
        &mut self,
        unit_id: ObjectId,
        end: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        unit.movement.path.clear();
        unit.movement.path.push(end);
        unit.movement.path_cursor = unit.movement.path.cursor_start();
        unit.motion.navigation.is_attack_path = false;
        unit.motion.collision.can_path_through_units = false;
        unit.orders.last_command_source =
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
        unit.refresh_follow_path_extra_distance();
        unit.set_adjust_destinations(!unit.motion.locomotor.ultra_accurate);
        unit.set_destination_with_operation(
            end,
            &mut self.feedback.movement_events.writer(self.timing.frame),
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            self.timing.frame,
            &mut presentation_effects.reborrow_for_world(
                &mut self.partition_manager,
                &self.host_trigger_world,
                &self.team_factory,
            ),
        );
        unit.set_ai_state(
            AIState::Moving,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        unit.status.moving = true;
        true
    }

    pub(super) fn register_garrison_exit_path(&mut self, unit_id: ObjectId) {
        self.resolve_installed_path_layers(unit_id);
        if let Some(goal) = self
            .objects
            .get(&unit_id)
            .and_then(|p| p.movement.target_position)
        {
            self.register_path_goal(unit_id, goal);
        }
    }
}

#[cfg(test)]
#[test]
fn garrison_non_enclosing_burst_preserves_the_riders_station() {
    use crate::game_logic::{
        ContainModuleKind, ContainModuleMetadata, KindOf, Team, ThingTemplate,
    };

    let mut world = GameLogic::new();
    let mut fort = ThingTemplate::new("OpenFort");
    fort.add_kind_of(KindOf::Structure).set_health(1000.);
    fort.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(2),
        is_enclosing_container: false,
        ..Default::default()
    };
    let mut guard = ThingTemplate::new("FortGuard");
    guard.add_kind_of(KindOf::Infantry).set_health(100.);
    world.definitions.templates.insert("OpenFort".into(), fort);
    world
        .definitions
        .templates
        .insert("FortGuard".into(), guard);
    let origin = Vec3::new(40., 0., 40.);
    let fort = world.create_object("OpenFort", Team::USA, origin).unwrap();
    let guard = world
        .create_object("FortGuard", Team::USA, Vec3::new(46., 8., 42.))
        .unwrap();
    let station = world.host_object(guard).unwrap().get_position();
    assert_ne!(station, origin);

    assert!(world.garrison_exit_occupant_via_door(guard, fort).unwrap());
    let rider = world.host_object(guard).unwrap();
    assert_eq!(rider.get_position(), station);
    assert_eq!(rider.ai_state(), AIState::Moving);
    assert!(rider.movement.target_position.is_some());
}
