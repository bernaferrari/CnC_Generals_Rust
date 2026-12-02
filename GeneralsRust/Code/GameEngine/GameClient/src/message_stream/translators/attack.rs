use super::*;

/// Presentation-catalog attack residual used only when no receiving world is
/// bound. This retains the explicit host harness behavior without consulting
/// whichever object registry happens to be active.
fn selection_attack_result_from_presentation(
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> CanAttackResult {
    let Some(target) = translator_catalog_entry(target_id) else {
        return CanAttackResult::NotPossible;
    };
    if !dual_target_status_ok(&target) {
        return CanAttackResult::NotPossible;
    }
    if target.effectively_stealthed && !translator_entry_is_local(&target) {
        return CanAttackResult::NotPossible;
    }
    if target.shroud_status >= 2 && !translator_entry_is_local(&target) {
        return CanAttackResult::NotPossible;
    }
    let local = translator_local_team_name();
    if local.is_empty() || translator_entry_apparent_team(&target) == local {
        return CanAttackResult::NotPossible;
    }
    let any_local = selection.iter().any(|id| {
        translator_catalog_entry(*id).is_some_and(|sel| {
            translator_entry_is_local(&sel)
                && !sel.destroyed
                && !sel.sold
                && !sel.disabled
                && !sel.under_construction
                && !sel.masked
                && !sel.unselectable
        })
    });
    if any_local {
        CanAttackResult::Possible
    } else {
        CanAttackResult::NotPossible
    }
}

pub(super) fn selection_attack_result(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
    exact_selection_port: Option<&gamelogic::helpers::ClientSelectionPort>,
) -> CanAttackResult {
    if let Some(port) = exact_selection_port {
        return port.selection_attack_result(local_player, selection, target_id);
    }
    selection_attack_result_from_presentation(selection, target_id)
}

pub(super) fn selection_can_attack_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
    exact_selection_port: Option<&gamelogic::helpers::ClientSelectionPort>,
) -> bool {
    matches!(
        selection_attack_result(local_player, selection, target_id, exact_selection_port),
        CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
    )
}

/// Exact-world override predicate. Without a receiving world there is no
/// special-power module authority, so the ownerless path fails closed.
pub(super) fn selection_can_override_special_power_destination_in_world(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    special_power_type: u32,
    exact_selection_port: Option<&gamelogic::helpers::ClientSelectionPort>,
) -> bool {
    exact_selection_port
        .map(|port| {
            port.selection_can_override_special_power_destination(
                local_player,
                selection,
                special_power_type,
            )
        })
        .unwrap_or(false)
}

/// Exact-world object attack result. The ownerless presentation harness keeps
/// only its stamped catalog residual; no active object registry is consulted.
pub(super) fn selection_attack_result_in_world(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
    exact_selection_port: Option<&gamelogic::helpers::ClientSelectionPort>,
) -> CanAttackResult {
    selection_attack_result(local_player, selection, target_id, exact_selection_port)
}

/// Exact-world force-attack object result. No receiving world means no attack
/// authority and therefore a fail-closed result.
pub(super) fn selection_force_attack_object_result_in_world(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
    exact_selection_port: Option<&gamelogic::helpers::ClientSelectionPort>,
) -> CanAttackResult {
    exact_selection_port
        .map(|port| port.selection_force_attack_object_result(local_player, selection, target_id))
        .unwrap_or(CanAttackResult::NotPossible)
}

/// Exact-world force-attack position result. Spawn, contain, weapon, terrain,
/// and shroud evaluation remain inside the receiving world.
pub(super) fn selection_force_attack_position_result_in_world(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    world: &Coord3D,
    exact_selection_port: Option<&gamelogic::helpers::ClientSelectionPort>,
) -> CanAttackResult {
    let Some(port) = exact_selection_port else {
        return CanAttackResult::NotPossible;
    };
    let logic_pos = LogicCoord3D::new(world.x, world.y, world.z);
    port.selection_force_attack_position_result(local_player, selection, &logic_pos)
}

pub(super) fn pending_command_selection_valid(
    pending: &PendingCommand,
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    let actions = SelectionActionEvaluator::new(
        local_player,
        selection,
        crate::gui::ingame_ui::InGameUI::selection_port(ui),
    );
    match pending.command_type {
        CommandType::DoAttackObject | CommandType::DoWeaponAtObject => {
            pending_fire_weapon_can_target_object(pending, local_player, selection, target_id, ui)
        }
        CommandType::DoSpecialPower | CommandType::DoSpecialPowerAtObject => {
            pending_special_power_can_target_object(pending, local_player, selection, target_id, ui)
        }
        CommandType::Enter => actions.can_enter_target(target_id),
        CommandType::DoRepair => actions.can_repair_target(target_id),
        CommandType::GetRepaired => actions.can_get_repaired_target(target_id),
        CommandType::GetHealed => actions.can_get_healed_target(target_id),
        CommandType::ResumeConstruction => actions.can_resume_construction_target(target_id),
        CommandType::Dock => actions.can_dock_at_target(target_id),
        _ => true,
    }
}

pub(super) fn pending_command_position_valid(
    pending: &PendingCommand,
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    position: &Coord3D,
    object_in_way: Option<ObjectID>,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    match pending.command_type {
        CommandType::DoAttackObject
        | CommandType::DoWeaponAtObject
        | CommandType::DoWeaponAtLocation => pending_fire_weapon_can_target_position(
            pending,
            local_player,
            selection,
            position,
            object_in_way,
            ui,
        ),
        CommandType::DoSpecialPower | CommandType::DoSpecialPowerAtLocation => {
            pending_special_power_can_target_position(
                local_player,
                selection,
                position,
                object_in_way,
                ui,
            )
        }
        _ => true,
    }
}

pub(super) fn current_local_selection(
    local_player: i32,
    exact_selection_port: Option<&gamelogic::helpers::ClientSelectionPort>,
) -> HashSet<ObjectID> {
    let mut selection_ids = HashSet::new();
    if local_player < 0 {
        return selection_ids;
    }
    if let Some(objects) = exact_selection_port.and_then(|port| port.selected_objects(local_player)) {
        selection_ids.extend(objects);
    }
    selection_ids
}
