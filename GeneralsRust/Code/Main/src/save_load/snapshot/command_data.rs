//! Shared limits for saved world commands and native Shift plans. A small
//! serialized group order can allocate a separate path for each actor on
//! the next tick. Bound the expanded work before installing either queue.
use crate::command_system::{
    CommandType::*, DropTarget, GameCommand, GuardTarget, PowerTarget, WeaponTarget,
};
use crate::game_logic::ObjectId;
use std::collections::HashSet;

pub(crate) const MAX_COMMANDS: usize = 16_384;
pub(crate) const MAX_GROUP: usize = 65_536;
pub(crate) const MAX_ITEMS: usize = 1_048_576;
const MAX_NAME: usize = 4096;

#[derive(Default)]
pub(crate) struct CommandBudget {
    used: usize,
    seen: HashSet<ObjectId>,
}

impl CommandBudget {
    /// Validate the data and count its cost. The owner of each queue
    /// decides which players and object identities can issue the command.
    pub(crate) fn admit(&mut self, command: &GameCommand) -> bool {
        let mut group = |ids: &[ObjectId]| {
            self.seen.clear();
            ids.len() <= MAX_GROUP && ids.iter().all(|&id| self.seen.insert(id))
        };
        if !group(&command.selected_units) {
            return false;
        }
        let actors = command.selected_units.len();
        let mut items = actors;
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
            FollowWaypointPath { waypoints, .. } | AttackFollowWaypointPath { waypoints, .. } => {
                route(waypoints)
            }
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
            } => template_name.len() <= MAX_NAME && location.is_finite() && orientation.is_finite(),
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
                group(units)
            }
            CreateTeamSlot { slot, units } => {
                items += units.len();
                *slot < 10 && group(units)
            }
            SelectTeamSlot { slot } | AddTeamSlot { slot } => *slot < 10,
            EnableRetaliationMode { player_index, .. } => *player_index == command.player_id,
            Invalid => false,
            _ => true,
        };
        self.used = self.used.saturating_add(items);
        valid && self.used <= MAX_ITEMS
    }
}

fn valid_power(target: &PowerTarget) -> bool {
    target.location_angle().is_finite() && target.location_pos().is_none_or(|p| p.is_finite())
}

/// Some commands carry a target separately from the selection. A group sale
/// deliberately ignores the legacy single-object field.
pub(crate) fn referenced_object(command: &GameCommand) -> Option<ObjectId> {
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
