use super::*;

pub(super) fn pending_command_accepts_object(options: u32) -> bool {
    options
        & (CMD_NEED_TARGET_ENEMY_OBJECT
            | CMD_NEED_TARGET_NEUTRAL_OBJECT
            | CMD_NEED_TARGET_ALLY_OBJECT
            | CMD_NEED_TARGET_PRISONER)
        != 0
}

pub(super) fn pending_command_accepts_position(options: u32) -> bool {
    options & (CMD_NEED_TARGET_POS | CMD_ATTACK_OBJECTS_POSITION) != 0
}

pub(super) fn relationship_to_target(
    local_player_id: i32,
    target_id: ObjectID,
    exact_selection_port: Option<&gamelogic::helpers::ClientSelectionPort>,
) -> Option<Relationship> {
    if local_player_id < 0 {
        return None;
    }
    if let Some(port) = exact_selection_port {
        // C++ CommandXlat.cpp:1503-1531 evaluates the local player's
        // relationship to the target object's team in the receiving world.
        return port.player_relationship_to_object(local_player_id, target_id);
    }
    // Ownerless presentation harness residual. Without a receiving world, no
    // process-active roster or object registry is consulted.
    let entry = translator_catalog_entry(target_id)?;
    let local = translator_local_team_name();
    if local.is_empty() {
        return None;
    }
    if entry.shroud_status >= 2 && !translator_entry_is_local(&entry) {
        return None;
    }
    if entry.destroyed || entry.sold || entry.masked || entry.unselectable {
        return None;
    }
    if entry.effectively_stealthed && !translator_entry_is_local(&entry) {
        return None;
    }
    let apparent = translator_entry_apparent_team(&entry);
    Some(if apparent == local {
        Relationship::Allies
    } else if apparent == "Neutral" || local == "Neutral" {
        Relationship::Neutral
    } else {
        Relationship::Enemies
    })
}


pub(super) fn is_prisoner_target(
    target_id: ObjectID,
    exact_selection_port: Option<&gamelogic::helpers::ClientSelectionPort>,
) -> bool {
    if let Some(port) = exact_selection_port {
        return port.object_is_prisoner_target(target_id).unwrap_or(false);
    }
    // Ownerless presentation harness residual; no active object registry.
    let Some(e) = translator_catalog_entry(target_id) else {
        return false;
    };
    if !dual_target_status_ok(&e) || e.disabled {
        return false;
    }
    if e.shroud_status >= 2 && !translator_entry_is_local(&e) {
        return false;
    }
    if e.effectively_stealthed && !translator_entry_is_local(&e) {
        return false;
    }
    translator_entry_has_kind(&e, "CanSurrender")
        || translator_entry_has_kind(&e, "Prison")
        || translator_entry_has_kind(&e, "PowTruck")
}


pub(super) fn pending_command_target_allowed(
    options: u32,
    local_player_id: i32,
    target_id: ObjectID,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    let exact_selection_port = crate::gui::ingame_ui::InGameUI::selection_port(ui);
    let needs_enemy = options & CMD_NEED_TARGET_ENEMY_OBJECT != 0;
    let needs_neutral = options & CMD_NEED_TARGET_NEUTRAL_OBJECT != 0;
    let needs_ally = options & CMD_NEED_TARGET_ALLY_OBJECT != 0;
    let needs_prisoner = options & CMD_NEED_TARGET_PRISONER != 0;

    if !(needs_enemy || needs_neutral || needs_ally || needs_prisoner) {
        return true;
    }

    if needs_prisoner && is_prisoner_target(target_id, exact_selection_port.as_ref()) {
        return true;
    }

    let Some(relationship) =
        relationship_to_target(local_player_id, target_id, exact_selection_port.as_ref())
    else {
        return false;
    };

    if needs_enemy && matches!(relationship, Relationship::Enemies) {
        return true;
    }
    if needs_neutral && matches!(relationship, Relationship::Neutral) {
        return true;
    }
    if needs_ally && matches!(relationship, Relationship::Allies) {
        return true;
    }

    false
}

pub(super) fn weapon_slot_from_u32(value: u32) -> WeaponSlotType {
    match value {
        1 => WeaponSlotType::Secondary,
        2 => WeaponSlotType::Tertiary,
        _ => WeaponSlotType::Primary,
    }
}

pub(super) fn pending_weapon_slot(pending: &PendingCommand) -> WeaponSlotType {
    weapon_slot_from_u32(pending.source_object_id)
}

pub(super) fn pending_special_power_payload(
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> Option<(crate::helpers::PendingSpecialPower, SpecialPowerTemplate)> {
    let power = ui.get_pending_special_power()?;
    let __sp = get_special_power_store()?;
    let store = __sp.read().ok()?;
    let template = store
        .find_special_power_template_by_id(power.power_id)?
        .clone();
    Some((power, template))
}

pub(super) fn pending_fire_weapon_can_target_object(
    pending: &PendingCommand,
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    let slot = pending_weapon_slot(pending);
    let Some(port) = crate::gui::ingame_ui::InGameUI::selection_port(ui) else {
        return false;
    };
    port.pending_fire_weapon_can_target_object(local_player, selection, target_id, slot)
}


pub(super) fn pending_fire_weapon_can_target_position(
    pending: &PendingCommand,
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    position: &Coord3D,
    object_in_way: Option<ObjectID>,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    let slot = pending_weapon_slot(pending);
    let logic_pos = LogicCoord3D::new(position.x, position.y, position.z);
    let Some(port) = crate::gui::ingame_ui::InGameUI::selection_port(ui) else {
        return false;
    };
    port.pending_fire_weapon_can_target_position(
        local_player,
        selection,
        &logic_pos,
        object_in_way,
        slot,
    )
}


pub(super) fn pending_special_power_can_target_object(
    _pending: &PendingCommand,
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    let Some(port) = crate::gui::ingame_ui::InGameUI::selection_port(ui) else {
        return false;
    };
    let Some(power) = ui.get_pending_special_power() else {
        return true;
    };
    port.pending_special_power_can_target_object(
        local_player,
        selection,
        target_id,
        power.power_id,
        power.source_object_id,
        power.options,
    )
    .unwrap_or(true)
}


pub(super) fn pending_special_power_can_target_position(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    position: &Coord3D,
    object_in_way: Option<ObjectID>,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> bool {
    let Some(port) = crate::gui::ingame_ui::InGameUI::selection_port(ui) else {
        return false;
    };
    let Some(power) = ui.get_pending_special_power() else {
        return true;
    };
    let logic_pos = LogicCoord3D::new(position.x, position.y, position.z);
    port.pending_special_power_can_target_position(
        local_player,
        selection,
        &logic_pos,
        power.power_id,
        power.source_object_id,
        object_in_way,
        power.options,
    )
    .unwrap_or(true)
}


pub(super) fn pending_command_for_object(
    pending: &PendingCommand,
    target: ObjectID,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> Option<GameMessageType> {
    match pending.command_type {
        CommandType::CombatDropAtObject => Some(GameMessageType::CombatDropAtObject(target)),
        CommandType::DoWeaponAtObject | CommandType::DoAttackObject => {
            if pending.options & CMD_ATTACK_OBJECTS_POSITION != 0 {
                None
            } else {
                Some(GameMessageType::DoWeaponAtObject(
                    pending.source_object_id,
                    target,
                ))
            }
        }
        CommandType::DoSpecialPowerAtObject | CommandType::DoSpecialPower => {
            if !pending_command_accepts_object(pending.options) {
                return None;
            }
            ui.get_pending_special_power().map(|power| {
                GameMessageType::DoSpecialPowerAtObject(
                    power.power_id,
                    target,
                    power.options,
                    power.source_object_id,
                )
            })
        }
        CommandType::ConvertToCarbomb => Some(GameMessageType::ConvertToCarbomb(
            pending.source_object_id,
            target,
        )),
        CommandType::CaptureBuilding => Some(GameMessageType::CaptureBuilding(
            pending.source_object_id,
            target,
        )),
        CommandType::DisableVehicleHack => Some(GameMessageType::DisableVehicleHack(
            pending.source_object_id,
            target,
        )),
        CommandType::StealCashHack => Some(GameMessageType::StealCashHack(
            pending.source_object_id,
            target,
        )),
        CommandType::DisableBuildingHack => Some(GameMessageType::DisableBuildingHack(
            pending.source_object_id,
            target,
        )),
        CommandType::SnipeVehicle => Some(GameMessageType::SnipeVehicle(
            pending.source_object_id,
            target,
        )),
        CommandType::DoGuardObject => Some(GameMessageType::DoGuardObject(target, 0)),
        CommandType::Enter => Some(GameMessageType::Enter(0, target)),
        CommandType::DoRepair => Some(GameMessageType::DoRepair(target)),
        CommandType::GetRepaired => Some(GameMessageType::GetRepaired(target)),
        CommandType::GetHealed => Some(GameMessageType::GetHealed(target)),
        CommandType::ResumeConstruction => Some(GameMessageType::ResumeConstruction(target)),
        CommandType::Dock => Some(GameMessageType::Dock(target)),
        _ => None,
    }
}

pub(super) fn pending_command_hint_for_object(
    pending: &PendingCommand,
    _local_player: i32,
    local_player_u32: Option<u32>,
    selection: &HashSet<ObjectID>,
    target: ObjectID,
) -> Option<GameMessageType> {
    match pending.command_type {
        CommandType::ConvertToCarbomb => Some(GameMessageType::ConvertToCarbombHint(target)),
        CommandType::CaptureBuilding => Some(GameMessageType::CaptureBuildingHint(target)),
        CommandType::DisableVehicleHack
        | CommandType::StealCashHack
        | CommandType::DisableBuildingHack => Some(GameMessageType::HackHint(target)),
        CommandType::Enter => {
            if selection_can_hijack_target(local_player_u32, selection, target) {
                Some(GameMessageType::HijackHint(target))
            } else if selection_can_sabotage_target(local_player_u32, selection, target) {
                Some(GameMessageType::SabotageHint(target))
            } else {
                Some(GameMessageType::EnterHint(target))
            }
        }
        CommandType::DoRepair => Some(GameMessageType::DoRepairHint(target)),
        CommandType::GetRepaired => Some(GameMessageType::GetRepairedHint(target)),
        CommandType::GetHealed => Some(GameMessageType::GetHealedHint(target)),
        CommandType::ResumeConstruction => Some(GameMessageType::ResumeConstructionHint(target)),
        CommandType::Dock => Some(GameMessageType::DockHint(target)),
        CommandType::DoAttackMoveTo => None,
        CommandType::DoGuardPosition | CommandType::DoGuardObject => None,
        _ => {
            if selection_can_capture_building_target(local_player_u32, selection, target) {
                Some(GameMessageType::CaptureBuildingHint(target))
            } else if selection_can_disable_vehicle_hack_target(local_player_u32, selection, target)
                || selection_can_steal_cash_hack_target(local_player_u32, selection, target)
                || selection_can_disable_building_hack_target(local_player_u32, selection, target)
            {
                Some(GameMessageType::HackHint(target))
            } else {
                None
            }
        }
    }
}

pub(super) fn pending_command_hint_for_position(
    pending: &PendingCommand,
    position: Coord3D,
) -> Option<GameMessageType> {
    match pending.command_type {
        CommandType::DoAttackMoveTo => Some(GameMessageType::DoAttackMoveToHint(position)),
        CommandType::SetRallyPoint => Some(GameMessageType::SetRallyPointHint(position)),
        CommandType::DoSpecialPowerAtLocation
        | CommandType::DoWeaponAtLocation
        | CommandType::CombatDropAtLocation => None,
        CommandType::DoGuardPosition => None,
        CommandType::DoGuardObject => None,
        CommandType::PlaceBeacon | CommandType::RemoveBeacon => None,
        _ if pending_command_accepts_position(pending.options) => {
            Some(GameMessageType::DoMoveToHint(position))
        }
        _ => None,
    }
}

pub(super) fn pending_command_for_position(
    pending: &PendingCommand,
    position: Coord3D,
    object_in_way: Option<ObjectID>,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> Option<GameMessageType> {
    match pending.command_type {
        CommandType::CombatDropAtLocation => Some(GameMessageType::CombatDropAtLocation(position)),
        CommandType::DoWeaponAtLocation | CommandType::DoAttackObject => {
            if !(pending_command_accepts_position(pending.options)
                || pending.options & CMD_ATTACK_OBJECTS_POSITION != 0)
            {
                return None;
            }
            Some(GameMessageType::DoWeaponAtLocation(
                pending.source_object_id,
                position,
            ))
        }
        CommandType::DoSpecialPowerAtLocation | CommandType::DoSpecialPower => {
            if !pending_command_accepts_position(pending.options) {
                return None;
            }
            ui.get_pending_special_power().map(|power| {
                GameMessageType::DoSpecialPowerAtLocation(
                    power.power_id,
                    position,
                    -1.0,
                    object_in_way.unwrap_or(generals_game_domain::primitives::INVALID_ID),
                    power.options,
                    power.source_object_id,
                )
            })
        }
        CommandType::DoAttackMoveTo => Some(GameMessageType::DoAttackMoveTo(position)),
        CommandType::DoGuardPosition => Some(GameMessageType::DoGuardPosition(position, 0)),
        CommandType::Evacuate => {
            if pending_command_accepts_position(pending.options) {
                Some(GameMessageType::EvacuateAtLocation(position))
            } else {
                Some(GameMessageType::Evacuate)
            }
        }
        CommandType::PlaceBeacon => Some(GameMessageType::PlaceBeacon(position.clone())),
        CommandType::RemoveBeacon => Some(GameMessageType::RemoveBeacon(position.clone())),
        CommandType::SetRallyPoint => Some(GameMessageType::SetRallyPoint(
            pending.source_object_id,
            position,
        )),
        _ => None,
    }
}

pub(super) fn pending_command_messages_for_position(
    pending: &PendingCommand,
    position: Coord3D,
    selection: &HashSet<ObjectID>,
    object_in_way: Option<ObjectID>,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> Vec<GameMessageType> {
    if pending.command_type == CommandType::SetRallyPoint {
        let mut ids: Vec<ObjectID> = selection.iter().copied().collect();
        ids.sort_unstable();
        return ids
            .into_iter()
            .map(|id| GameMessageType::SetRallyPoint(id, position.clone()))
            .collect();
    }

    pending_command_for_position(pending, position, object_in_way, ui)
        .into_iter()
        .collect()
}

pub(super) fn selection_source_object_id(
    selection: &HashSet<ObjectID>,
    local_player_u32: Option<u32>,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> ObjectID {
    if let Some(port) = crate::gui::ingame_ui::InGameUI::selection_port(ui) {
        let ids: Vec<ObjectID> = selection.iter().copied().collect();
        return local_player_u32
            .and_then(|player| port.first_locally_controlled_object(player as i32, &ids))
            .unwrap_or(generals_game_domain::primitives::INVALID_ID);
    }
    // Ownerless presentation harness residual. It uses only stamped local
    // presentation facts and never the process-active object registry.
    if selection.is_empty() {
        return 0;
    }
    let usable_local = |e: &crate::presentation_translator_residual::TranslatorCatalogEntry| {
        translator_entry_is_local(e)
            && !e.destroyed
            && !e.sold
            && !e.disabled
            && !e.under_construction
            && !e.masked
            && !e.unselectable
    };
    for &id in selection {
        if let Some(e) = translator_catalog_entry(id) {
            if usable_local(&e) {
                return id;
            }
        }
    }
    0
}
