//! The world owns all admitted input until the next command phase, including
//! AI and script commands. Native Shift plans have not reached this queue yet.
use super::WorldSnapshot;
use crate::command_system::{
    CommandType::*, DropTarget, GameCommand, GuardTarget, PowerTarget, WeaponTarget,
};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct PendingCommands(VecDeque<GameCommand>);

const MAX_COMMANDS: usize = 16_384;
const MAX_GROUP: usize = 65_536;
const MAX_ITEMS: usize = 1_048_576;
const MAX_NAME: usize = 4096;

impl PendingCommands {
    pub(super) fn capture(world: &GameLogic) -> Self {
        let mut queue = world.command_queue.clone();
        // An actor or target may have disappeared between input and capture.
        // Keep surviving squad members, never retarget a dead object's order.
        let mut seen = HashSet::new();
        let exists = |id: ObjectId| world.host_object(id).is_some();
        queue.retain_mut(|command| {
            let Some(player) = crate::command_executor::pending_command_player(world, command) else {
                return false;
            };
            let owned = |id: ObjectId| {
                world.host_object(id).is_some_and(|o| {
                    o.owner_player_id
                        .map_or(o.team == player.team, |owner| owner == player.id)
                })
            };
            if referenced_object(command).is_some_and(|id| !exists(id))
                || source_object(command).is_some_and(|id| !owned(id))
            {
                return false;
            }
            let mut prune = |ids: &mut Vec<ObjectId>, require_owned: bool| {
                seen.clear();
                let was_empty = ids.is_empty();
                ids.retain(|&id| {
                    seen.insert(id) && if require_owned { owned(id) } else { exists(id) }
                });
                was_empty || !ids.is_empty()
            };
            // Check ownership before pruning. Removing a captured member
            // first would let a rejected order execute on its former squad.
            prune(&mut command.selected_units, false);
            match &mut command.command_type {
                // A point selection may inspect an opponent or civilian.
                CreateSelectedGroup { units, .. }
                | CreateSelectedGroupNoSound { units, .. }
                | RemoveFromSelectedGroup { units } => prune(units, false),
                CreateTeamSlot { units, .. } => prune(units, true),
                _ => true,
            }
        });
        Self(queue)
    }

    pub(super) fn restore(&self, world: &mut GameLogic) {
        // Replacing is intentional. Re-admission records the input twice,
        // while draining here would execute a paused player's orders early.
        world.command_queue.clone_from(&self.0);
    }

    pub(super) fn validate(&self, snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
        let invalid = || SaveLoadError::Corrupted("invalid pending command queue".into());
        if self.0.len() > MAX_COMMANDS {
            return Err(invalid());
        }
        let mut seen = HashSet::new();
        let mut remaining = MAX_ITEMS;
        for command in &self.0 {
            let Some(player) = snapshot.players.iter().find(|p| p.id == command.player_id) else {
                return Err(invalid());
            };
            let owned = |id: ObjectId| {
                snapshot.objects.get(&id).is_some_and(|o| {
                    o.owner_player_id
                        .map_or(o.team == player.team, |owner| owner == player.id)
                })
            };
            let mut group = |ids: &[ObjectId], require_owned: bool| {
                seen.clear();
                ids.len() <= MAX_GROUP
                    && ids.iter().all(|&id| {
                        seen.insert(id)
                            && if require_owned {
                                owned(id)
                            } else {
                                snapshot.objects.contains_key(&id)
                            }
                    })
            };
            let actors = command.selected_units.len();
            let mut items = actors;
            if !group(
                &command.selected_units,
                !matches!(command.command_type, ViewCommandCenter),
            ) || referenced_object(command).is_some_and(|id| !snapshot.objects.contains_key(&id))
                || source_object(command).is_some_and(|id| !owned(id))
            {
                return Err(invalid());
            }
            let mut route = |path: &[glam::Vec3]| {
                // Each mover gets its own copy in the pathfinding queue.
                // Still bound the stored route if the selection is empty.
                items = items.saturating_add(path.len().saturating_mul(actors.max(1)));
                path.len() <= MAX_GROUP && path.iter().all(|p| p.is_finite())
            };
            let valid = match &command.command_type {
                Move { destination }
                | AttackMoveTo { destination, .. }
                | ForceMoveTo { destination }
                | AddWaypoint { destination }
                | TightenToPosition { destination }
                | MoveToAndEvacuate { destination, .. }
                | DoSalvage { destination } => destination.is_finite(),
                MoveTo {
                    destination,
                    waypoints,
                } => destination.is_finite() && route(waypoints),
                FollowWaypointPath { waypoints, .. }
                | AttackFollowWaypointPath { waypoints, .. } => route(waypoints),
                DoCommandButtonUsingWaypoints { button, waypoints } => {
                    button.len() <= MAX_NAME && route(waypoints)
                }
                DoCommandButtonAtPosition { button, location } => {
                    button.len() <= MAX_NAME && location.is_finite()
                }
                DoCommandButton { button } | DoCommandButtonAtObject { button, .. } => {
                    button.len() <= MAX_NAME
                }
                ForceAttackGround { location }
                | SetRallyPoint { location }
                | OverrideSpecialPowerDestination { location }
                | Guard {
                    target: GuardTarget::Position(location),
                    ..
                }
                | DoWeapon {
                    target: WeaponTarget::Location(location),
                    ..
                }
                | CombatDrop {
                    target: DropTarget::Location(location),
                }
                | ViewRadarAt { position: location } => location.is_finite(),
                AttackPosition { location, .. } => location.is_none_or(|p| p.is_finite()),
                AttackArea {
                    center,
                    radius,
                    polygon_name,
                } => {
                    center.is_finite()
                        && radius.is_finite()
                        && polygon_name.as_ref().is_none_or(|s| s.len() <= MAX_NAME)
                }
                DoSpecialPower { target, .. } => valid_power(target),
                DoSpecialPowerWithMetadata {
                    target,
                    special_power_name,
                    command_button_name,
                    ..
                } => {
                    valid_power(target)
                        && special_power_name.len() <= MAX_NAME
                        && command_button_name.len() <= MAX_NAME
                }
                Build {
                    template_name,
                    location,
                } => template_name.len() <= MAX_NAME && location.is_finite(),
                DozerConstruct {
                    template_name,
                    location,
                    orientation,
                } => {
                    template_name.len() <= MAX_NAME
                        && location.is_finite()
                        && orientation.is_finite()
                }
                DozerConstructLine {
                    template_name,
                    start,
                    end,
                }
                | DozerConstructLineFacing {
                    template_name,
                    start,
                    end,
                    ..
                } => {
                    template_name.len() <= MAX_NAME
                        && start.is_finite()
                        && end.is_finite()
                        && !matches!(command.command_type, DozerConstructLineFacing { orientation, .. } if !orientation.is_finite())
                }
                QueueUnitCreate {
                    template_name,
                    quantity,
                } => {
                    // Execution attempts each production for each factory.
                    items = items.saturating_add(actors.saturating_mul(*quantity as usize));
                    *quantity <= MAX_GROUP as u32 && template_name.len() <= MAX_NAME
                }
                CancelUnitCreate { template_name }
                | PurchaseScience {
                    science_name: template_name,
                }
                | SetEmoticon {
                    name: template_name,
                    ..
                }
                | QueueUpgrade {
                    upgrade_name: template_name,
                }
                | CancelUpgrade {
                    upgrade_name: template_name,
                }
                | SetBeaconText {
                    text: template_name,
                } => template_name.len() <= MAX_NAME,
                PlaceBeacon { location, text } => location.is_finite() && text.len() <= MAX_NAME,
                PromoteQueuedUnit { earlier, later, .. } => {
                    earlier.len() <= MAX_NAME && later.len() <= MAX_NAME
                }
                CreateSelectedGroup { units, .. }
                | CreateSelectedGroupNoSound { units, .. }
                | RemoveFromSelectedGroup { units } => {
                    items += units.len();
                    group(units, false)
                }
                CreateTeamSlot { slot, units } => {
                    items += units.len();
                    *slot < 10 && group(units, true)
                }
                SelectTeamSlot { slot } | AddTeamSlot { slot } => *slot < 10,
                EnableRetaliationMode { player_index, .. } => *player_index == player.id,
                Invalid => false,
                _ => true,
            };
            if !valid || items > remaining {
                return Err(invalid());
            }
            remaining -= items;
        }
        Ok(())
    }
}

fn valid_power(target: &PowerTarget) -> bool {
    target.location_angle().is_finite() && target.location_pos().is_none_or(|p| p.is_finite())
}

fn source_object(command: &GameCommand) -> Option<ObjectId> {
    match command.command_type {
        DoSpecialPowerWithMetadata {
            source_object_id, ..
        } if source_object_id != 0 => Some(ObjectId(source_object_id)),
        Sell { object_id } if command.selected_units.is_empty() => Some(object_id),
        DozerCancelConstruct { object_id } => Some(object_id),
        _ => None,
    }
}

/// Some commands carry a target separately from the selection. A group sale
/// deliberately ignores the legacy single-object field.
fn referenced_object(command: &GameCommand) -> Option<ObjectId> {
    let id = match &command.command_type {
        Attack { target_id }
        | AttackObject { target_id }
        | ForceAttackObject { target_id }
        | Gather { target_id }
        | ResumeConstruction { target_id }
        | Enter { target_id }
        | Repair { target_id }
        | GetRepaired { target_id }
        | GetHealed { target_id }
        | Dock { target_id }
        | Hijack { target_id }
        | Sabotage { target_id }
        | ConvertToCarbomb { target_id }
        | CaptureBuilding { target_id }
        | SnipeVehicle { target_id }
        | PlantTimedDemoCharge { target_id }
        | PlantRemoteDemoCharge { target_id }
        | StealCashHack { target_id }
        | DisableVehicleHack { target_id }
        | HackerDisableBuilding { target_id }
        | DisguiseAsVehicle { target_id }
        | PlantBoobyTrap { target_id }
        | DoCommandButtonAtObject {
            target: target_id, ..
        }
        | Guard {
            target: GuardTarget::Object(target_id),
            ..
        }
        | DoSpecialPower {
            target: PowerTarget::Object(target_id),
            ..
        }
        | DoSpecialPowerWithMetadata {
            target: PowerTarget::Object(target_id),
            ..
        }
        | DoWeapon {
            target: WeaponTarget::Object(target_id),
            ..
        }
        | CombatDrop {
            target: DropTarget::Object(target_id),
        } => *target_id,
        _ => return None,
    };
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use crate::save_load::SnapshotBuilder;
    use glam::Vec3;

    #[test]
    fn pending_commands_budget_includes_each_movers_route() {
        let mut live = GameLogic::new();
        live.add_player(Player::new(0, Team::USA, "Local", true));
        let mut template = ThingTemplate::new("SavedFighter");
        template.set_health(100.);
        live.templates.insert(template.name.clone(), template);
        let count = MAX_ITEMS / MAX_GROUP;
        let selected_units: Vec<_> = (0..count)
            .map(|_| {
                live.create_object_for_player("SavedFighter", 0, Vec3::ZERO)
                    .unwrap()
            })
            .collect();
        let snapshot = SnapshotBuilder::new().create_world_snapshot(&live).unwrap();
        let route = |points| {
            PendingCommands(VecDeque::from([GameCommand {
                command_type: FollowWaypointPath {
                    waypoints: vec![Vec3::X; points],
                    exact: true,
                    as_team: true,
                },
                selected_units: selected_units.clone(),
                player_id: 0,
                command_id: 0,
                timestamp: std::time::SystemTime::UNIX_EPOCH,
                modifier_keys: Default::default(),
            }]))
        };
        assert!(route(MAX_GROUP - 1).validate(&snapshot).is_ok());
        assert!(route(MAX_GROUP).validate(&snapshot).is_err());
    }

    #[test]
    fn pending_commands_prune_lost_actors_and_reject_invalid_snapshots_before_replacement() {
        let mut live = GameLogic::new();
        live.add_player(Player::new(0, Team::USA, "Local", true));
        let mut template = ThingTemplate::new("SavedFighter");
        template.set_health(100.);
        live.templates.insert(template.name.clone(), template);
        let id = live
            .create_object_for_player("SavedFighter", 0, Vec3::ZERO)
            .unwrap();
        let missing = ObjectId(200_000);
        let command = |command_type| GameCommand {
            command_type,
            player_id: 0,
            command_id: 0,
            timestamp: std::time::SystemTime::UNIX_EPOCH,
            selected_units: vec![missing, id],
            modifier_keys: Default::default(),
        };
        live.queue_command(command(AttackObject { target_id: missing }));
        live.queue_command(command(MoveTo {
            destination: Vec3::Z,
            waypoints: vec![Vec3::X],
        }));
        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&live).unwrap();
        let queue = &snapshot.world_runtime.pending_commands.0;
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].selected_units, [id]);
        assert_eq!(live.command_queue.len(), 2);
        let old_queue = live.command_queue.clone();
        for bad in [
            AttackObject { target_id: missing },
            MoveTo {
                destination: Vec3::ZERO,
                waypoints: vec![Vec3::NAN],
            },
            QueueUnitCreate {
                template_name: "Bomb".into(),
                quantity: u32::MAX,
            },
            CreateTeamSlot {
                slot: 11,
                units: vec![id],
            },
            CreateTeamSlot {
                slot: 0,
                units: vec![id, id],
            },
        ] {
            snapshot.world_runtime.pending_commands.0[0].command_type = bad;
            assert!(builder.restore_from_snapshot(&snapshot, &mut live).is_err());
            assert_eq!(live.command_queue, old_queue);
            assert!(live.host_object(id).is_some());
        }
    }

    #[test]
    fn pending_commands_reject_mixed_ownership_but_keep_inspection_and_dedup_local_actors() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        world.add_player(Player::new(1, Team::USA, "Enemy", false));
        let mut template = ThingTemplate::new("Fighter");
        template.set_health(100.);
        world.templates.insert(template.name.clone(), template);
        let [mine, captured] = [0, 1].map(|player| {
            world
                .create_object_for_player("Fighter", player, Vec3::ZERO)
                .unwrap()
        });
        let mut enqueue = |command_type, selected_units| {
            world.queue_command(GameCommand {
                command_type,
                selected_units,
                player_id: 0,
                command_id: 0,
                timestamp: std::time::SystemTime::UNIX_EPOCH,
                modifier_keys: Default::default(),
            })
        };
        enqueue(Stop, vec![captured]);
        enqueue(Stop, vec![mine, captured, mine]);
        enqueue(Stop, vec![mine, mine]);
        enqueue(
            CreateTeamSlot {
                slot: 3,
                units: vec![captured, mine, mine],
            },
            vec![],
        );
        enqueue(
            CreateSelectedGroup {
                create_new: true,
                units: vec![captured],
            },
            vec![],
        );
        enqueue(ViewCommandCenter, vec![captured]);
        let snapshot = SnapshotBuilder::new()
            .create_world_snapshot(&world)
            .unwrap();
        let queue = &snapshot.world_runtime.pending_commands.0;
        assert_eq!(queue.len(), 4);
        assert_eq!(queue[0].selected_units, [mine]);
        assert_eq!(
            queue[1].command_type,
            CreateTeamSlot {
                slot: 3,
                units: vec![mine]
            }
        );
        assert_eq!(
            queue[2].command_type,
            CreateSelectedGroup {
                create_new: true,
                units: vec![captured]
            }
        );
        assert_eq!(queue[3].selected_units, [captured]);
        assert_eq!(world.command_queue.len(), 6);
        let mixed = world.command_queue[1].clone();
        let mut executor = crate::command_executor::CommandExecutor::new(&mut world, 0);
        assert_eq!(
            executor.execute_command(mixed).unwrap(),
            crate::command_system::CommandResult::InvalidCommand
        );
        let restored = WorldSnapshot::from_bytes(&snapshot.to_bytes().unwrap()).unwrap();
        restored.world_runtime.pending_commands.restore(&mut world);
        assert_eq!(world.command_queue, *queue);
    }

    #[test]
    fn old_world_runtime_without_pending_commands_restores_an_empty_queue() {
        use super::super::WorldRuntimeSnapshot;
        let mut runtime = serde_json::to_value(WorldRuntimeSnapshot::default()).unwrap();
        runtime
            .as_object_mut()
            .unwrap()
            .remove("pending_commands")
            .unwrap();
        let bytes = generals_save::named::encode(&runtime).unwrap();
        let decoded: WorldRuntimeSnapshot = generals_save::named::decode_exact(&bytes).unwrap();
        assert!(decoded.pending_commands.0.is_empty());
    }
}
