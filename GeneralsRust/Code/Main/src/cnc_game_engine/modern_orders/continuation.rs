//! Unissued Shift orders belong to the native player. The simulation already
//! saves active paths and tasks. Replaying either here would issue them twice.
use super::{CommandType, GameCommand, GameLogic, PlannedOrder, PlannedOrders, Vec3, order_point};
use serde::{Deserialize, Serialize};

/// Keep the frozen click for targets hidden by fog. Gesture state, animation
/// clocks and cached paths are specific to the old display and start fresh.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(in crate::cnc_game_engine) struct SavedPlans(Vec<(GameCommand, Vec3)>);

const MAX_ORDERS: usize = 16_384;
const MAX_MEMBERS: usize = 65_536;
const MAX_PLAN_ITEMS: usize = 1_048_576;

impl PlannedOrders {
    /// Borrow the waiting commands in order. Bulk queries need only one
    /// traversal, including while the simulation owns the live queue.
    pub(in crate::cnc_game_engine) fn waiting_commands(&self) -> impl Iterator<Item = &GameCommand> {
        self.entries.iter().map(|entry| &entry.command)
    }
}

impl SavedPlans {
    pub(in crate::cnc_game_engine) fn capture(orders: &PlannedOrders) -> Self {
        Self(
            orders
                .entries
                .iter()
                .map(|e| (e.command.clone(), e.point))
                .collect(),
        )
    }

    /// Called on both capture and detached decode, before replacing the world.
    pub(in crate::cnc_game_engine) fn validate(&self) -> Result<(), String> {
        use CommandType::*;
        if self.0.len() > MAX_ORDERS {
            return Err("too many planned orders".into());
        }
        let mut items = 0_usize;
        let mut seen = std::collections::HashSet::new();
        for (command, point) in &self.0 {
            // Use the same list of queueable commands as input admission.
            if !point.is_finite() || order_point(&command.command_type, *point) != Some(*point) {
                return Err("invalid planned order or click".into());
            }
            seen.clear();
            let actors = &command.selected_units;
            if actors.is_empty()
                || actors.len() > MAX_MEMBERS
                || actors.iter().any(|&id| !seen.insert(id))
            {
                return Err("invalid planned order selection".into());
            }
            items += actors.len();
            match &command.command_type {
                MoveTo { waypoints, .. } => {
                    if waypoints.len() > MAX_MEMBERS || waypoints.iter().any(|p| !p.is_finite()) {
                        return Err("invalid planned route".into());
                    }
                    // MoveTo installs a separate route for every actor.
                    items = items.saturating_add(actors.len().saturating_mul(waypoints.len()));
                }
                DozerConstruct {
                    template_name,
                    orientation,
                    ..
                }
                | DozerConstructLineFacing {
                    template_name,
                    orientation,
                    ..
                } => {
                    if template_name.is_empty()
                        || template_name.len() > 4096
                        || !orientation.is_finite()
                        || matches!(&command.command_type, DozerConstructLineFacing { end, .. } if !end.is_finite())
                    {
                        return Err("invalid planned construction".into());
                    }
                }
                _ => {}
            }
            if items > MAX_PLAN_ITEMS {
                return Err("planned order queue exceeds the input budget".into());
            }
        }
        Ok(())
    }

    /// Resolve saved identities against the admitted roster, never the world
    /// being replaced. A lost member should not cancel the rest of its group.
    pub(in crate::cnc_game_engine) fn restore(self, world: &GameLogic) -> PlannedOrders {
        use CommandType::*;
        let mut orders = PlannedOrders::default();
        for (mut command, point) in self.0 {
            if !world.is_local_player(command.player_id) {
                continue;
            }
            // A target that disappeared while its order waited must not be
            // resolved later against a reused object ID.
            if let AttackObject { target_id }
            | ForceAttackObject { target_id }
            | Repair { target_id }
            | ResumeConstruction { target_id }
            | GetRepaired { target_id }
            | GetHealed { target_id } = &command.command_type
                && world.host_object(*target_id).is_none()
            {
                continue;
            }
            command.selected_units.retain(|&id| {
                world.is_object_locally_controlled(id)
                    && world.host_object(id).is_some_and(|o| o.is_alive())
            });
            if !command.selected_units.is_empty() {
                orders.entries.push(PlannedOrder { command, point });
            }
        }
        orders
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate};

    fn world() -> GameLogic {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        world.add_player(Player::new(1, Team::GLA, "Opponent", false));
        for id in [7, 8, 9] {
            let mut template = ThingTemplate::new("QueueVehicle");
            template.set_health(100.);
            template.add_kind_of(KindOf::Vehicle);
            let mut actor = Object::new(
                template,
                ObjectId(id),
                if id == 9 { Team::GLA } else { Team::USA },
            );
            actor.owner_player_id = Some(u32::from(id == 9));
            world.add_object(actor);
        }
        world
    }

    fn order(actors: &[u32], kind: CommandType) -> PlannedOrder {
        PlannedOrder {
            point: order_point(&kind, Vec3::Z * 150.).unwrap(),
            command: GameCommand {
                command_type: kind,
                player_id: 0,
                command_id: 12,
                timestamp: std::time::SystemTime::UNIX_EPOCH,
                selected_units: actors.iter().copied().map(ObjectId).collect(),
                modifier_keys: Default::default(),
            },
        }
    }

    #[test]
    fn worker_job_counts_merge_plans_and_admitted_orders_without_counting_foreign_groups() {
        use crate::cnc_game_engine::selection::pending_worker_jobs;
        let mut world = world();
        let mut plans = PlannedOrders::default();
        let task = CommandType::Repair { target_id: ObjectId(9) };
        world.command_queue.push_back(order(&[7], task.clone()).command);
        plans.entries.push(order(&[7, 8], task.clone()));
        plans.entries.push(order(&[8], task.clone()));
        let mut foreign = order(&[7, 8], task);
        foreign.command.player_id = 1;
        plans.entries.push(foreign);

        let frozen = pending_worker_jobs(None, &plans, 0);
        assert_eq!(frozen.get(&ObjectId(7)), Some(&1));
        assert_eq!(frozen.get(&ObjectId(8)), Some(&2));
        let live = pending_worker_jobs(Some(&world), &plans, 0);
        assert_eq!(live.get(&ObjectId(7)), Some(&2));
        assert_eq!(live.get(&ObjectId(8)), Some(&2));
        assert_eq!(world.command_queue.len(), 1);
        assert_eq!(plans.entries.len(), 3);
    }

    #[test]
    fn waiting_group_and_followups_resume_once_after_the_active_task() {
        let mut world = world();
        let actor = ObjectId(7);
        let target = ObjectId(9);
        world.host_object_mut(actor).unwrap().waiting_for_path = true;
        let route = CommandType::MoveTo {
            destination: Vec3::X * 180.,
            waypoints: vec![Vec3::X * 75.],
        };
        let attack = CommandType::AttackObject { target_id: target };
        let build = CommandType::DozerConstruct {
            template_name: "Factory".into(),
            location: Vec3::X * 300.,
            orientation: 1.2,
        };
        let mut plan = PlannedOrders::default();
        plan.editing = true;
        plan.entries.push(order(&[8, 7], route.clone()));
        plan.entries.push(order(&[7], attack.clone()));
        plan.entries.push(order(&[8], build.clone()));
        assert!(plan.ready(&world).is_empty());
        let bytes = generals_save::encode(&SavedPlans::capture(&plan)).unwrap();
        let decoded: SavedPlans = generals_save::decode(&bytes).unwrap();
        decoded.validate().unwrap();
        world.set_fixture_object_position(target, Vec3::Z * 380.);
        let mut restored = decoded.restore(&world);
        assert!(!restored.editing);
        assert_eq!(
            restored.points(actor).collect::<Vec<_>>(),
            [Vec3::X * 180., Vec3::Z * 150.]
        );
        assert!(restored.ready(&world).is_empty());
        world.host_object_mut(actor).unwrap().waiting_for_path = false;
        let first = restored.ready(&world);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].selected_units, [ObjectId(8), actor]);
        assert_eq!(first[0].command_type, route);
        let next = restored.ready(&world);
        assert_eq!(next.len(), 2);
        assert_eq!(next[0].command_type, attack);
        assert_eq!(next[1].command_type, build);
        assert!(!restored.needs_tick());
        assert!(world.command_queue.is_empty());
    }

    #[test]
    fn restore_checks_issuer_selection_and_target_against_the_loaded_world() {
        let world = world();
        let mut plan = PlannedOrders::default();
        let move_order = CommandType::AddWaypoint {
            destination: Vec3::X,
        };
        let mut foreign = order(&[8], move_order.clone());
        foreign.command.player_id = 1;
        plan.entries.push(foreign);
        plan.entries.push(order(
            &[7],
            CommandType::AttackObject {
                target_id: ObjectId(42),
            },
        ));
        plan.entries.push(order(&[9, 7, 42], move_order));
        let mut restored = SavedPlans::capture(&plan).restore(&world);
        let ready = restored.ready(&world);
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].selected_units, [ObjectId(7)]);
        assert!(!restored.needs_tick());
    }

    #[test]
    fn planned_orders_budget_includes_each_movers_route() {
        let count = MAX_PLAN_ITEMS / MAX_MEMBERS;
        let ids: Vec<_> = (1..=count as u32).collect();
        let route = |points| {
            let entry = order(
                &ids,
                CommandType::MoveTo {
                    destination: Vec3::Z,
                    waypoints: vec![Vec3::X; points],
                },
            );
            SavedPlans(vec![(entry.command, entry.point)])
        };
        assert!(route(MAX_MEMBERS - 1).validate().is_ok());
        assert!(route(MAX_MEMBERS).validate().is_err());
    }

    #[test]
    fn invalid_plans_fail_before_admission() {
        let entry = order(
            &[7],
            CommandType::AddWaypoint {
                destination: Vec3::X,
            },
        );
        let saved = SavedPlans(vec![(entry.command, entry.point)]);
        for kind in [
            CommandType::Stop,
            CommandType::ForceMoveTo {
                destination: Vec3::Z,
            },
            CommandType::MoveTo {
                destination: Vec3::X,
                waypoints: vec![Vec3::NAN],
            },
            CommandType::DozerConstructLineFacing {
                template_name: "Fence".into(),
                start: Vec3::X,
                end: Vec3::NAN,
                orientation: 0.,
            },
        ] {
            let mut invalid = saved.clone();
            invalid.0[0].0.command_type = kind;
            assert!(invalid.validate().is_err());
        }
        let mut invalid = saved.clone();
        invalid.0[0].0.selected_units.push(ObjectId(7));
        assert!(invalid.validate().is_err());
        let oversized = SavedPlans(vec![saved.0[0].clone(); MAX_ORDERS + 1]);
        assert!(oversized.validate().is_err());
    }
}
