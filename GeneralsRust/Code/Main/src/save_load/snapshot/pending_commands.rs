//! The world owns all admitted input until the next command phase, including
//! AI and script commands. Native Shift plans have not reached this queue yet.
use super::WorldSnapshot;
use super::command_data::{CommandBudget, MAX_COMMANDS, referenced_object};
use crate::command_system::{CommandType::*, GameCommand};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct PendingCommands(VecDeque<GameCommand>);

impl PendingCommands {
    pub(super) fn capture(world: &GameLogic) -> Self {
        let mut queue = world.command_queue.clone();
        // An actor or target may have disappeared between input and capture.
        // Keep surviving squad members, never retarget a dead object's order.
        let mut seen = HashSet::new();
        let exists = |id: ObjectId| world.host_object(id).is_some();
        queue.retain_mut(|command| {
            let Some(player) = crate::command_executor::pending_command_player(world, command)
            else {
                return false;
            };
            let owned = |id: ObjectId| {
                world
                    .host_object(id)
                    .is_some_and(|o| world.object_owned_by_player(o, player.id))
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
        let mut budget = CommandBudget::default();
        for command in &self.0 {
            let Some(player) = snapshot.players.iter().find(|p| p.id == command.player_id) else {
                return Err(invalid());
            };
            let owned = |id: ObjectId| {
                snapshot.objects.get(&id).is_some_and(|o| {
                    o.owner_player_id.or_else(|| {
                        crate::game_logic::Player::sole_faction_owner(
                            o.team,
                            snapshot.players.iter().map(|p| (p.id, p.team)),
                        )
                    }) == Some(player.id)
                })
            };
            if !budget.admit(command) {
                return Err(invalid());
            }
            let exists = |id: &ObjectId| snapshot.objects.contains_key(id);
            let selection_valid = match &command.command_type {
                ViewCommandCenter => command.selected_units.iter().all(exists),
                _ => command.selected_units.iter().copied().all(owned),
            };
            let members_valid = match &command.command_type {
                CreateSelectedGroup { units, .. }
                | CreateSelectedGroupNoSound { units, .. }
                | RemoveFromSelectedGroup { units } => units.iter().all(exists),
                CreateTeamSlot { units, .. } => units.iter().copied().all(owned),
                _ => true,
            };
            if !selection_valid
                || !members_valid
                || referenced_object(command).is_some_and(|id| !exists(&id))
                || source_object(command).is_some_and(|id| !owned(id))
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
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

#[cfg(test)]
mod tests {
    use super::super::command_data::{MAX_GROUP, MAX_ITEMS};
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
        live.definitions.templates.insert(template.name.clone(), template);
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
        live.definitions.templates.insert(template.name.clone(), template);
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
        world.definitions.templates.insert(template.name.clone(), template);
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
    fn team_only_orders_need_one_unambiguous_owner_live_and_in_the_archive() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        let mut template = ThingTemplate::new("Unassigned");
        template.set_health(100.);
        world.definitions.templates.insert(template.name.clone(), template);
        let id = world
            .create_object_for_player("Unassigned", 0, Vec3::ZERO)
            .unwrap();
        world.host_object_mut(id).unwrap().owner_player_id = None;
        let command = GameCommand {
            command_type: Stop,
            player_id: 0,
            command_id: 0,
            timestamp: std::time::UNIX_EPOCH,
            selected_units: vec![id],
            modifier_keys: Default::default(),
        };
        world.queue_command(command.clone());
        let builder = SnapshotBuilder::new();
        let single = builder.create_world_snapshot(&world).unwrap();
        let pending = &single.world_runtime.pending_commands;
        assert_eq!(pending.0.len(), 1);
        assert!(pending.validate(&single).is_ok());
        world.add_player(Player::new(1, Team::USA, "Opponent", false));
        let shared = builder.create_world_snapshot(&world).unwrap();
        assert!(shared.world_runtime.pending_commands.0.is_empty());
        assert!(pending.validate(&shared).is_err());
        let mut executor = crate::command_executor::CommandExecutor::new(&mut world, 0);
        assert_eq!(
            executor.execute_command(command).unwrap(),
            crate::command_system::CommandResult::InvalidCommand
        );
    }

    #[test]
    fn incomplete_world_runtime_cannot_silently_erase_orders_or_match_state() {
        use super::super::WorldRuntimeSnapshot;
        let runtime = serde_json::to_value(WorldRuntimeSnapshot::default()).unwrap();
        let rejects_missing = |parent: Option<&str>, field: &str| {
            let mut damaged = runtime.clone();
            let record = match parent {
                Some(key) => &mut damaged[key],
                None => &mut damaged,
            };
            assert!(record.as_object_mut().unwrap().remove(field).is_some(), "{field}");
            let bytes = generals_save::named::encode(&damaged).unwrap();
            let error = generals_save::named::decode_exact::<WorldRuntimeSnapshot>(&bytes)
                .unwrap_err();
            assert!(error.to_string().contains(field), "{field} missing from {parent:?}, got {error}");
        };
        for field in ["pending_commands", "dynamics", "extras", "motion_rules", "crews"] {
            rejects_missing(None, field);
        }
        for field in ["landscape", "atmosphere", "fieldcraft", "air_drops", "last_bases"] {
            rejects_missing(Some("dynamics"), field);
        }
    }
}
