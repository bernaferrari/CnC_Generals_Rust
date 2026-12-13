//! Modern single-player input. Hold future clicks here until the receiving
//! actors are free. Only real, ready commands enter the normal recorder and
//! simulation queue. No clock, input polling or AI changes in the executor.
use super::CnCGameEngine;
use crate::command_system::{CommandType, GameCommand};
use crate::game_logic::{AIState, GameLogic, GameMode, Object, ObjectId};
use glam::Vec3;
use std::collections::HashSet;
use winit::keyboard::{Key, NamedKey};

#[derive(Default)]
pub(super) struct PlannedOrders(Vec<PlannedOrder>);

struct PlannedOrder {
    command: GameCommand,
    // Freeze the point clicked. Rendering future targets must never track a
    // moving enemy through shroud.
    point: Vec3,
}

fn order_point(order: &CommandType, click: Vec3) -> Option<Vec3> {
    use CommandType::*;
    match order {
        AddWaypoint { destination }
        | MoveTo { destination, .. }
        | AttackMoveTo { destination, .. }
        | ForceMoveTo { destination } => Some(*destination),
        DozerConstruct { location, .. } => Some(*location),
        DozerConstructLineFacing { start, .. } => Some(*start),
        Repair { .. }
        | GetRepaired { .. }
        | GetHealed { .. }
        | ResumeConstruction { .. }
        | AttackObject { .. }
        | ForceAttackObject { .. } => Some(click),
        _ => None,
    }
}

fn replaces_plan(order: &CommandType) -> bool {
    use CommandType::*;
    order_point(order, Vec3::ZERO).is_some()
        || matches!(
            order,
            Stop | Guard { .. }
                | Scatter
                | Patrol
                | Enter { .. }
                | Gather { .. }
                | ForceAttackGround { .. }
                | CaptureBuilding { .. }
                | DozerCancelConstruct { .. }
        )
}

fn busy(actor: &Object, append_movement: bool) -> bool {
    actor.dozer_task_build_target().is_some()
        || actor.dozer_task_repair_target().is_some()
        || (!append_movement && actor.waiting_for_path)
        || match actor.ai_state() {
            AIState::Moving => !append_movement,
            AIState::Attacking
            | AIState::AttackMoving
            | AIState::Constructing
            | AIState::Repairing
            | AIState::SeekingRepair
            | AIState::SeekingHealing
            | AIState::Entering
            | AIState::Capturing
            | AIState::Exiting => true,
            _ => false,
        }
}

impl PlannedOrders {
    pub(super) fn clear_for(&mut self, actors: &[ObjectId]) {
        self.0.retain_mut(|entry| {
            entry
                .command
                .selected_units
                .retain(|id| !actors.contains(id));
            !entry.command.selected_units.is_empty()
        });
    }

    pub(super) fn points(&self, actor: ObjectId) -> impl Iterator<Item = Vec3> + '_ {
        self.0
            .iter()
            .filter(move |entry| entry.command.selected_units.contains(&actor))
            .map(|entry| entry.point)
    }

    fn wait_for_previous(&self, world: &GameLogic, command: &GameCommand) -> bool {
        let append = matches!(command.command_type, CommandType::AddWaypoint { .. });
        // Native ADD_WAYPOINT appends to a moving unit's real FollowPath.
        // Never convert a construction, repair or attack into a move.
        command.selected_units.iter().any(|&id| {
            self.points(id).next().is_some()
                || world
                    .host_object(id)
                    .is_some_and(|actor| busy(actor, append))
                || world.command_queue.iter().any(|earlier| {
                    earlier.selected_units.contains(&id)
                        && replaces_plan(&earlier.command_type)
                        && !(append
                            && matches!(
                                earlier.command_type,
                                CommandType::MoveTo { .. } | CommandType::AddWaypoint { .. }
                            ))
                })
        })
    }

    fn ready(&mut self, world: &GameLogic) -> Vec<GameCommand> {
        let mut ready = Vec::new();
        let mut occupied = HashSet::new();
        // Keep group destinations together. Independent selections progress
        // concurrently, even when an earlier group is still busy.
        self.0.retain_mut(|entry| {
            let command = &mut entry.command;
            command.selected_units.retain(|&id| {
                world.is_object_locally_controlled(id)
                    && world.host_object(id).is_some_and(|actor| actor.is_alive())
            });
            if command.selected_units.is_empty() {
                return false;
            }
            let blocked = command.selected_units.iter().any(|id| {
                occupied.contains(id)
                    || world
                        .host_object(*id)
                        .is_some_and(|actor| busy(actor, false))
            });
            occupied.extend(command.selected_units.iter().copied());
            if !blocked {
                ready.push(command.clone());
            }
            blocked
        });
        ready
    }
}

impl CnCGameEngine {
    pub(super) fn modern_shift_order(&self) -> bool {
        self.modern_camera_enabled()
            && self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
            && self.live_multiplayer.is_none()
            && matches!(
                self.game_logic.game_mode(),
                GameMode::SinglePlayer | GameMode::Skirmish
            )
    }

    pub(super) fn plan_user_order(&mut self, command: GameCommand) -> Option<GameCommand> {
        if !replaces_plan(&command.command_type) {
            return Some(command);
        }
        if self.modern_shift_order()
            && command.player_id == self.local_player_id_for_ui()
            && let Some(point) = order_point(&command.command_type, self.mouse_world_position)
            && self
                .planned_orders
                .wait_for_previous(&self.game_logic, &command)
        {
            self.planned_orders.0.push(PlannedOrder { command, point });
            return None;
        }
        if !matches!(command.command_type, CommandType::AddWaypoint { .. }) {
            self.planned_orders.clear_for(&command.selected_units);
        }
        Some(command)
    }

    pub(super) fn issue_ready_orders(&mut self) {
        if self.planned_orders.0.is_empty() {
            return;
        }
        if !self.modern_camera_enabled()
            || self.live_multiplayer.is_some()
            || !matches!(
                self.game_logic.game_mode(),
                GameMode::SinglePlayer | GameMode::Skirmish
            )
        {
            self.planned_orders = Default::default();
            return;
        }
        if !self.host_effective_input_enabled() || !self.game_logic.command_queue.is_empty() {
            return;
        }
        for order in self.planned_orders.ready(&self.game_logic) {
            // C++ replay messages resolve the issuing player's selection at
            // dispatch. A queued order can mature long after the human selects
            // a different squad. Preserve both lists without changing the HUD.
            let player = order.player_id;
            let current = self.ui_selected_ids(player);
            if current == order.selected_units {
                self.host_queue_command(order);
            } else {
                self.host_admit_selection_command(player, order.selected_units.clone(), false);
                self.host_queue_command(order);
                self.host_admit_selection_command(player, current, false);
            }
        }
    }
}

// Use ProductionExitUpdate's actual local X/Y floor coordinates. Factories
// often open on a side, not along local +X. Ignore a zero/vertical-only exit.
#[cfg(feature = "game_client")]
fn factory_exit_arrow(
    origin: Vec3,
    facing: f32,
    start: [f32; 3],
    rally: [f32; 3],
) -> Option<[Vec3; 4]> {
    let hull = glam::Mat4::from_rotation_y(facing);
    let point =
        |[x, y, _]: [f32; 3]| origin + Vec3::Y * 1.5 + hull.transform_vector3(Vec3::new(x, 0., y));
    let start = point(start);
    let end = point(rally);
    let direction = (end - start).try_normalize()?;
    let tip = end + direction * 12.;
    let side = direction.cross(Vec3::Y) * 5.;
    let base = tip - direction * 7.;
    Some([start, tip, base + side, base - side])
}

#[cfg(feature = "game_client")]
impl CnCGameEngine {
    pub(super) fn modern_order_paths(
        &self,
        hovered: Option<ObjectId>,
    ) -> Vec<crate::presentation_frame::waypoint_overlay::WaypointOverlayPath> {
        use crate::presentation_frame::waypoint_overlay::{WaypointOverlayPath, WaypointPathStyle};
        let mut paths = self.planned_orders.paths(&self.game_logic, hovered);
        if let Some(preview) = self.pending_structure_placement.as_ref()
            && let Some(exit) = self
                .game_logic
                .get_templates()
                .get(&preview.template)
                .and_then(|template| template.production_exit_metadata)
            && let Some([start, tip, left, right]) = factory_exit_arrow(
                self.placement_origin(preview.anchor),
                preview.facing,
                exit.unit_create_point,
                exit.natural_rally_point,
            )
        {
            // Direction only. The authoritative pathfinder still chooses the
            // exact walkable cell for the produced unit after it emerges.
            paths.push(WaypointOverlayPath {
                origin: start,
                goals: vec![tip],
                style: WaypointPathStyle::Rally,
            });
            paths.push(WaypointOverlayPath {
                origin: left,
                goals: vec![tip, right],
                style: WaypointPathStyle::Rally,
            });
        }
        paths
    }
}

#[cfg(feature = "game_client")]
impl PlannedOrders {
    fn paths(
        &self,
        world: &GameLogic,
        hovered: Option<ObjectId>,
    ) -> Vec<crate::presentation_frame::waypoint_overlay::WaypointOverlayPath> {
        use crate::presentation_frame::waypoint_overlay::{
            self, WaypointOverlayPath, WaypointPathStyle,
        };
        // Preserve Pathfinder/Listening Outpost reveal rules while showing
        // selected friendly routes outside the original Alt plotting mode.
        let mut paths = waypoint_overlay::capture(world, false, hovered);
        for &id in &world.selected_objects {
            let Some(actor) = world.host_object(id) else {
                continue;
            };
            if !world.is_object_locally_controlled(id)
                || !actor.is_alive()
                || actor.is_kind_of(crate::game_logic::KindOf::IgnoredInGui)
            {
                continue;
            }
            if let Some(rally) = actor.rally_point_for_exit().filter(|p| p.is_finite()) {
                // Lift slightly above the terrain to keep the line legible.
                paths.push(WaypointOverlayPath {
                    origin: actor.get_position() + Vec3::Y,
                    goals: vec![rally + Vec3::Y],
                    style: WaypointPathStyle::Rally,
                });
            }
            let mut goals = waypoint_overlay::active_goals(actor)
                .unwrap_or_default()
                .to_vec();
            let mut pending = self.points(id).peekable();
            if goals.is_empty() && pending.peek().is_some() {
                let construction = actor
                    .dozer_task_build_target()
                    .filter(|&target| world.is_object_locally_controlled(target))
                    .and_then(|target| world.host_object(target))
                    .map(|building| building.get_position());
                goals.extend(construction.or(actor.requested_destination));
            }
            goals.extend(pending);
            if !goals.is_empty() {
                paths.push(WaypointOverlayPath {
                    origin: actor.get_position(),
                    goals,
                    style: WaypointPathStyle::Selected,
                });
            }
        }
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    #[cfg(feature = "game_client")]
    #[test]
    fn placement_arrow_tracks_the_authored_factory_door_while_rotating() {
        let spawn = [0., -25., 0.];
        let rally = [0., -60., 0.];
        let [start, tip, _, _] = factory_exit_arrow(Vec3::ZERO, 0., spawn, rally).unwrap();
        assert_eq!(start.z, -25.);
        assert!(tip.z < -60.);
        let [_, tip, _, _] =
            factory_exit_arrow(Vec3::ZERO, std::f32::consts::FRAC_PI_2, spawn, rally).unwrap();
        assert!(tip.x < -60. && tip.z.abs() < 1e-4);
        assert_eq!(factory_exit_arrow(Vec3::ZERO, 0., spawn, spawn), None);
    }

    fn fixture() -> GameLogic {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        for id in [ObjectId(7), ObjectId(8)] {
            let mut template = ThingTemplate::new("PlannedOrdersFixture");
            template.set_health(100.);
            template.add_kind_of(KindOf::Vehicle);
            let mut actor = Object::new(template, id, Team::USA);
            actor.owner_player_id = Some(0);
            world.add_object(actor);
        }
        world
    }

    fn click(actor: u32, command_type: CommandType) -> GameCommand {
        GameCommand {
            command_type,
            player_id: 0,
            command_id: 0,
            timestamp: std::time::SystemTime::UNIX_EPOCH,
            selected_units: vec![ObjectId(actor)],
            modifier_keys: Default::default(),
        }
    }

    #[test]
    fn mixed_shift_orders_follow_the_assigned_builder_and_independent_groups() {
        let mut world = fixture();
        let builder = ObjectId(7);
        let build = CommandType::DozerConstruct {
            template_name: "Factory".into(),
            location: Vec3::X * 50.,
            orientation: 1.2,
        };
        let repair = CommandType::Repair {
            target_id: ObjectId(8),
        };
        let attack = CommandType::AttackObject {
            target_id: ObjectId(9),
        };
        let mut plan = PlannedOrders::default();
        assert!(!plan.wait_for_previous(&world, &click(7, build.clone())));
        world.command_queue.push_back(click(7, build.clone()));
        assert!(plan.wait_for_previous(&world, &click(7, repair.clone())));
        world.command_queue.clear();
        world
            .host_object_mut(builder)
            .unwrap()
            .set_dozer_task_build_target(Some(ObjectId(8)));
        for (actor, kind) in [(7, repair.clone()), (7, build.clone()), (8, attack.clone())] {
            plan.0.push(PlannedOrder {
                command: click(actor, kind),
                point: Vec3::Z,
            });
        }
        assert_eq!(plan.ready(&world)[0].command_type, attack);
        assert!(plan.ready(&world).is_empty());
        world
            .host_object_mut(builder)
            .unwrap()
            .set_dozer_task_build_target(None);
        let ready = plan.ready(&world);
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].command_type, repair);
        assert_eq!(plan.ready(&world)[0].command_type, build);
        assert!(plan.ready(&world).is_empty());
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn planned_routes_extend_live_waypoints_and_outlive_neither_stop_nor_selection() {
        let mut world = fixture();
        let actor = ObjectId(7);
        let first = Vec3::X * 50.;
        let next = Vec3::Z * 70.;
        world
            .host_object_mut(actor)
            .unwrap()
            .unit_ai_runtime
            .start_follow_path(vec![first]);
        world.selected_objects = vec![actor];
        let mut plan = PlannedOrders::default();
        let mut command = click(
            7,
            CommandType::AttackMoveTo {
                destination: next,
                max_shots: -1,
            },
        );
        command.selected_units.push(ObjectId(8));
        plan.0.push(PlannedOrder {
            command,
            point: next,
        });
        assert_eq!(plan.paths(&world, None)[0].goals, [first, next]);
        world.selected_objects.clear();
        assert!(plan.paths(&world, None).is_empty());
        plan.clear_for(&[actor]);
        world.selected_objects.push(actor);
        assert_eq!(plan.paths(&world, None)[0].goals, [first]);
        assert_eq!(plan.ready(&world)[0].selected_units, [ObjectId(8)]);
    }
}
