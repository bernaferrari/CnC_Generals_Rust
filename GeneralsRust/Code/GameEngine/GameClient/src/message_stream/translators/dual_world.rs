use super::*;

/// Wave 1047: dual catalog target legality for context enter/repair/resume.
#[inline]
pub(super) fn dual_target_status_ok(
    target: &crate::presentation_translator_residual::TranslatorCatalogEntry,
) -> bool {
    !target.destroyed && !target.sold && !target.unselectable && !target.masked
}

/// Wave 1047: dual catalog apparent-ally residual (local team == apparent team).
#[inline]
pub(super) fn dual_target_is_apparent_ally(
    target: &crate::presentation_translator_residual::TranslatorCatalogEntry,
) -> bool {
    let local = translator_local_team_name();
    if local.is_empty() {
        return false;
    }
    translator_entry_apparent_team(target) == local
}

/// Exact-world evaluator for context object actions.
///
/// Production translators construct this with the receiving UI's bound
/// `ClientSelectionPort`. The evaluator then resolves every ActionManager
/// object-target decision in that owning world and returns only booleans or
/// frozen positions. Ownerless translator harnesses have no receiving world;
/// they use the legacy free-function fallbacks below, including their
/// documented presentation-catalog residual behavior.
pub(super) struct SelectionActionEvaluator<'a> {
    local_player: Option<u32>,
    selection: &'a HashSet<ObjectID>,
    exact_selection_port: Option<gamelogic::helpers::ClientSelectionPort>,
}

impl<'a> SelectionActionEvaluator<'a> {
    pub(super) fn new(
        local_player: Option<u32>,
        selection: &'a HashSet<ObjectID>,
        exact_selection_port: Option<gamelogic::helpers::ClientSelectionPort>,
    ) -> Self {
        Self {
            local_player,
            selection,
            exact_selection_port,
        }
    }

    pub(super) fn can_override_special_power_destination(&self, special_power_type: u32) -> bool {
        selection_can_override_special_power_destination_in_world(
            self.local_player,
            self.selection,
            special_power_type,
            self.exact_selection_port.as_ref(),
        )
    }

    pub(super) fn attack_result(&self, target_id: ObjectID) -> CanAttackResult {
        selection_attack_result_in_world(
            self.local_player,
            self.selection,
            target_id,
            self.exact_selection_port.as_ref(),
        )
    }

    pub(super) fn can_attack_target(&self, target_id: ObjectID) -> bool {
        matches!(
            self.attack_result(target_id),
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        )
    }

    pub(super) fn can_enter_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_enter_target(self.local_player, self.selection, target_id);
        }
        selection_can_enter_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_repair_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_repair_target(self.local_player, self.selection, target_id);
        }
        selection_can_repair_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_get_repaired_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_get_repaired_target(
                self.local_player,
                self.selection,
                target_id,
            );
        }
        selection_can_get_repaired_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_get_healed_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_get_healed_target(
                self.local_player,
                self.selection,
                target_id,
            );
        }
        selection_can_get_healed_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_hijack_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_hijack_target(self.local_player, self.selection, target_id);
        }
        selection_can_hijack_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_sabotage_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_sabotage_target(
                self.local_player,
                self.selection,
                target_id,
            );
        }
        selection_can_sabotage_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_capture_building_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_capture_building_target(
                self.local_player,
                self.selection,
                target_id,
            );
        }
        selection_can_capture_building_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_disable_vehicle_hack_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_disable_vehicle_hack_target(
                self.local_player,
                self.selection,
                target_id,
            );
        }
        selection_can_disable_vehicle_hack_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_steal_cash_hack_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_steal_cash_hack_target(
                self.local_player,
                self.selection,
                target_id,
            );
        }
        selection_can_steal_cash_hack_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_disable_building_hack_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_disable_building_hack_target(
                self.local_player,
                self.selection,
                target_id,
            );
        }
        selection_can_disable_building_hack_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn pickup_crate_target(&self, target_id: ObjectID) -> Option<Coord3D> {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port
                .selection_pickup_crate_position(self.local_player, self.selection, target_id)
                .map(|pos| logic_to_message_coord(&pos));
        }
        selection_can_pickup_crate_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn salvage_target(&self, target_id: ObjectID) -> Option<Coord3D> {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port
                .selection_salvage_position(self.local_player, self.selection, target_id)
                .map(|pos| logic_to_message_coord(&pos));
        }
        selection_can_salvage_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_resume_construction_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_resume_construction_target(
                self.local_player,
                self.selection,
                target_id,
            );
        }
        selection_can_resume_construction_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_dock_at_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_dock_at_target(self.local_player, self.selection, target_id);
        }
        selection_can_dock_at_target(self.local_player, self.selection, target_id)
    }

    pub(super) fn can_convert_to_carbomb_target(&self, target_id: ObjectID) -> bool {
        if let Some(port) = self.exact_selection_port.as_ref() {
            return port.selection_can_convert_to_carbomb_target(
                self.local_player,
                self.selection,
                target_id,
            );
        }
        selection_can_convert_to_carbomb_target(self.local_player, self.selection, target_id)
    }
}

pub(super) fn selection_any_local_object_can_target<F>(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
    _can_do: F,
) -> bool
where
    F: FnMut(&gamelogic::object::Object, &gamelogic::object::Object) -> bool,
{
    let _ = local_player;
    if selection.is_empty() {
        return false;
    }
    // Ownerless presentation harness residual. Exact receiving-world calls are
    // answered by ClientSelectionPort before they reach this compatibility
    // function; no process-active object registry is consulted here.
    let Some(target) = translator_catalog_entry(target_id) else {
        return false;
    };
    if !dual_target_status_ok(&target) {
        return false;
    }
    if target.effectively_stealthed && !translator_entry_is_local(&target) {
        return false;
    }
    if target.shroud_status >= 2 && !translator_entry_is_local(&target) {
        return false;
    }
    selection.iter().any(|id| {
        translator_catalog_entry(*id).is_some_and(|sel| {
            translator_entry_is_local(&sel)
                && !sel.destroyed
                && !sel.sold
                && !sel.disabled
                && !sel.under_construction
                && !sel.masked
                && !sel.unselectable
        })
    })
}


pub(super) fn selection_can_enter_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    let _ = local_player;
    // Ownerless presentation harness residual. Receiving worlds are evaluated
    // by ClientSelectionPort in SelectionActionEvaluator before this fallback.
    let Some(target) = translator_catalog_entry(target_id) else {
        return false;
    };
    if !dual_target_status_ok(&target) {
        return false;
    }
    if target.shroud_status >= 2 && !translator_entry_is_local(&target) {
        return false;
    }
    if !dual_target_is_apparent_ally(&target) {
        return false;
    }
    let transportish = translator_entry_has_kind(&target, "Structure")
        || translator_entry_has_kind(&target, "Transport")
        || translator_entry_has_kind(&target, "Vehicle")
        || target.selectable;
    if !transportish {
        return false;
    }
    if target.max_garrison > 0 && target.occupant_count >= target.max_garrison {
        return false;
    }
    if target.under_construction || target.disabled {
        return false;
    }
    selection.iter().any(|id| {
        translator_catalog_entry(*id).is_some_and(|sel| {
            translator_entry_is_local(&sel)
                && !sel.destroyed
                && !sel.sold
                && !sel.disabled
                && !sel.under_construction
                && !sel.masked
                && !sel.unselectable
        })
    })
}


pub(super) fn selection_can_repair_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    let _ = local_player;
    // Ownerless presentation harness residual; exact repair admission lives in
    // ClientSelectionPort::selection_can_repair_target.
    let Some(target) = translator_catalog_entry(target_id) else {
        return false;
    };
    if !dual_target_status_ok(&target) || !dual_target_is_apparent_ally(&target) {
        return false;
    }
    if target.shroud_status >= 2 && !translator_entry_is_local(&target) {
        return false;
    }
    if target.under_construction {
        return false;
    }
    if target.health_maximum > 0.0 && target.health_current >= target.health_maximum {
        return false;
    }
    let repairable = translator_entry_has_kind(&target, "Structure")
        || translator_entry_has_kind(&target, "Vehicle")
        || translator_entry_has_kind(&target, "Dozer");
    if !repairable {
        return false;
    }
    selection.iter().any(|id| {
        translator_catalog_entry(*id).is_some_and(|sel| {
            translator_entry_is_local(&sel)
                && !sel.destroyed
                && !sel.sold
                && !sel.disabled
                && !sel.under_construction
                && !sel.masked
                && !sel.unselectable
                && (translator_entry_has_kind(&sel, "Dozer")
                    || translator_entry_has_kind(&sel, "Vehicle")
                    || sel.selectable)
        })
    })
}


pub(super) fn selection_can_get_repaired_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    selection_any_local_object_can_target(local_player, selection, target_id, |selected, target| {
        ActionManager::can_get_repaired_at(selected, target, CommandSourceType::FromPlayer)
    })
}

pub(super) fn selection_can_get_healed_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    selection_any_local_object_can_target(local_player, selection, target_id, |selected, target| {
        if !ActionManager::can_get_healed_at(selected, target, CommandSourceType::FromPlayer) {
            return false;
        }

        if let Some(contain) = target.get_contain() {
            if let Ok(contain_guard) = contain.lock() {
                if contain_guard.is_heal_contain() {
                    return false;
                }
            }
        }

        true
    })
}

pub(super) fn selection_can_hijack_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    selection_any_local_object_can_target(local_player, selection, target_id, |selected, target| {
        ActionManager::can_hijack_vehicle(selected, target, CommandSourceType::FromPlayer)
    })
}

pub(super) fn selection_can_sabotage_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    selection_any_local_object_can_target(local_player, selection, target_id, |selected, target| {
        ActionManager::can_sabotage_building(selected, target, CommandSourceType::FromPlayer)
    })
}

pub(super) fn selection_can_capture_building_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    selection_any_local_object_can_target(local_player, selection, target_id, |selected, target| {
        ActionManager::can_capture_building(selected, target, CommandSourceType::FromPlayer)
    })
}

pub(super) fn selection_can_disable_vehicle_hack_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    selection_any_local_object_can_target(local_player, selection, target_id, |selected, target| {
        ActionManager::can_disable_vehicle_via_hacking(
            selected,
            target,
            CommandSourceType::FromPlayer,
            true,
        )
    })
}

pub(super) fn selection_can_steal_cash_hack_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    selection_any_local_object_can_target(local_player, selection, target_id, |selected, target| {
        ActionManager::can_steal_cash_via_hacking(selected, target, CommandSourceType::FromPlayer)
    })
}

pub(super) fn selection_can_disable_building_hack_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    selection_any_local_object_can_target(local_player, selection, target_id, |selected, target| {
        ActionManager::can_disable_building_via_hacking(
            selected,
            target,
            CommandSourceType::FromPlayer,
        )
    })
}

pub(super) fn selection_can_pickup_crate_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> Option<Coord3D> {
    let _ = local_player;
    // Ownerless presentation harness residual; exact crate positions are
    // frozen by ClientSelectionPort::selection_pickup_crate_position.
    let target = translator_catalog_entry(target_id)?;
    if target.destroyed || target.sold || target.unselectable || target.masked || target.disabled {
        return None;
    }
    if target.shroud_status >= 2 && !translator_entry_is_local(&target) {
        return None;
    }
    if !translator_entry_has_kind(&target, "Crate") {
        return None;
    }
    let has_local_source = selection.iter().any(|id| {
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
    has_local_source.then(|| Coord3D::new(target.position[0], target.position[1], target.position[2]))
}


pub(super) fn selection_can_salvage_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> Option<Coord3D> {
    let _ = (local_player, selection, target_id);
    // There was never a presentation-catalog salvage approximation. Without a
    // receiving world, fail closed rather than consult active objects.
    None
}


pub(super) fn selection_can_resume_construction_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    let _ = local_player;
    // Ownerless presentation harness residual; exact resume validation lives
    // in ClientSelectionPort::selection_can_resume_construction_target.
    let Some(target) = translator_catalog_entry(target_id) else {
        return false;
    };
    if !dual_target_status_ok(&target) || !dual_target_is_apparent_ally(&target) {
        return false;
    }
    if target.shroud_status >= 2 && !translator_entry_is_local(&target) {
        return false;
    }
    if !target.under_construction {
        return false;
    }
    if !(translator_entry_has_kind(&target, "Structure") || target.selectable) {
        return false;
    }
    selection.iter().any(|id| {
        translator_catalog_entry(*id).is_some_and(|sel| {
            translator_entry_is_local(&sel)
                && !sel.destroyed
                && !sel.sold
                && !sel.disabled
                && !sel.under_construction
                && !sel.masked
                && !sel.unselectable
                && (translator_entry_has_kind(&sel, "Dozer") || sel.selectable)
        })
    })
}


pub(super) fn selection_can_dock_at_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    selection_any_local_object_can_target(local_player, selection, target_id, |selected, target| {
        ActionManager::can_dock_at(selected, target, CommandSourceType::FromPlayer)
    })
}

pub(super) fn selection_can_convert_to_carbomb_target(
    local_player: Option<u32>,
    selection: &HashSet<ObjectID>,
    target_id: ObjectID,
) -> bool {
    selection_any_local_object_can_target(local_player, selection, target_id, |selected, target| {
        ActionManager::can_convert_object_to_car_bomb(
            selected,
            target,
            CommandSourceType::FromPlayer,
        )
    })
}
