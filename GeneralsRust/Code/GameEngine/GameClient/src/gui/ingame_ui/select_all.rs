// C++ InGameUI::selectAllUnitsByType (InGameUI.cpp:95-140).
// Included by ingame_ui/mod.rs.

impl InGameUI {
    /// Select locally-controlled mass-selectable units, excluding dozers,
    /// harvesters, IGNORES_SELECT_ALL, contained/dead objects.
    pub fn select_all_units_by_type(
        &mut self,
        aircraft_only: bool,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<ObjectID> {
        let ids = collect_select_all_unit_ids(aircraft_only, window_query, ui);
        if ids.is_empty() {
            return ids;
        }
        if let Some(port) = InGameUI::selection_port(ui) {
            let _ = port.select_objects(self.player_id as i32, ids.clone(), SelectionType::Add);
            self.sync_selection_state_with_port(Some(&port));
        } else {
            // Ownerless compatibility harness: preserve the legacy active-world lookup.
            let selection_manager = get_selection_manager();
            if let Ok(mut manager) = selection_manager.write() {
                if let Some(selection) = manager.get_player_selection(self.player_id as i32) {
                    selection.select_objects(ids.clone(), SelectionType::Add);
                }
            }
            self.sync_selection_state();
        }
        ids
    }
}

fn select_all_kind_masks(aircraft_only: bool) -> (u128, u128) {
    let mut required = 0u128;
    let mut disqualifying = KindOf::Dozer.cpp_mask()
        | KindOf::Harvester.cpp_mask()
        | KindOf::IgnoresSelectAll.cpp_mask();
    if aircraft_only {
        required |= KindOf::Aircraft.cpp_mask();
    } else {
        disqualifying |= KindOf::Structure.cpp_mask();
    }
    (required, disqualifying)
}

fn collect_select_all_unit_ids(
    aircraft_only: bool,
    window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> Vec<ObjectID> {
    let max_select = ui.get_max_select_count();
    let (required, disqualifying) = select_all_kind_masks(aircraft_only);

    // C++ selectAllUnitsByType: screen region first, then whole map
    // (InGameUI.cpp:4877-4893). With a bound logic world, the object facts and
    // enumeration are evaluated by that world; the client supplies only the
    // ordered screen hit IDs it already derived from its drawable view.
    if let Some(port) = InGameUI::selection_port(ui) {
        let screen_ids = ui.with_drawable_manager(|manager, split_ui| {
            with_tactical_view_ref(|view| {
                view.iterate_drawables_in_region_with_manager(
                    Some((
                        IPoint2::new(0, 0),
                        IPoint2::new(view.width(), view.height()),
                    )),
                    &mut |x, y| window_query(x, y, split_ui),
                    manager,
                )
            })
        });
        let screen_ids = screen_ids.unwrap_or_else(|| {
            with_tactical_view_ref(|view| {
                view.iterate_drawables_in_region(
                    Some((
                        IPoint2::new(0, 0),
                        IPoint2::new(view.width(), view.height()),
                    )),
                    &mut |x, y| window_query(x, y, ui),
                )
            })
        });
        let player_id = ui.local_player_id();
        let mut chosen = port
            .select_all_unit_ids(player_id, required, disqualifying, Some(&screen_ids))
            .unwrap_or_default();
        let across_screen = !chosen.is_empty();
        if !across_screen {
            chosen = port
                .select_all_unit_ids(player_id, required, disqualifying, None)
                .unwrap_or_default();
        }
        if !chosen.is_empty() {
            let key = if across_screen {
                "GUI:SelectedAcrossScreen"
            } else {
                "GUI:SelectedAcrossMap"
            };
            ui.message(&GameText::fetch(key));
        } else {
            // C++ InGameUI.cpp:4821-4843: when nothing new is selected, still
            // show GUI:SelectedAcrossMap unless a structure is already selected.
            let has_selected_structure = port
                .selected_objects_kind_of(player_id, KindOf::Structure, false)
                .unwrap_or(false);
            if !has_selected_structure {
                ui.message(&GameText::fetch("GUI:SelectedAcrossMap"));
            }
        }
        if max_select > 0 && chosen.len() > max_select as usize {
            chosen.truncate(max_select as usize);
            let label = GameText::fetch("GUI:MaxSelectionSize");
            ui.message(
                &label
                    .replace("%d", &max_select.to_string())
                    .replace("%i", &max_select.to_string()),
            );
        }
        return chosen;
    }

    // Ownerless compatibility harness: retain the legacy process-active
    // registry lookup and its original ordering behavior.
    let mut selected = Vec::new();
    for obj_ref in OBJECT_REGISTRY.get_all_objects() {
        let Ok(obj) = obj_ref.read() else {
            continue;
        };
        if !obj.is_locally_controlled() || obj.is_contained() || obj.is_effectively_dead() {
            continue;
        }
        if obj
            .get_drawable()
            .and_then(|draw| draw.read().ok().map(|guard| guard.is_selected()))
            .unwrap_or(false)
        {
            continue;
        }
        if !obj.is_mass_selectable() {
            continue;
        }
        if obj.is_kind_of(KindOf::Dozer)
            || obj.is_kind_of(KindOf::Harvester)
            || obj.is_kind_of(KindOf::IgnoresSelectAll)
        {
            continue;
        }
        if aircraft_only && !obj.is_kind_of(KindOf::Aircraft) {
            continue;
        }
        if !aircraft_only && obj.is_kind_of(KindOf::Structure) {
            continue;
        }
        selected.push(obj.get_id());
    }

    let owned_screen_ids = ui.with_drawable_manager(|manager, split_ui| {
        with_tactical_view_ref(|view| {
            view.iterate_drawables_in_region_with_manager(
                Some((
                    IPoint2::new(0, 0),
                    IPoint2::new(view.width(), view.height()),
                )),
                &mut |x, y| window_query(x, y, split_ui),
                manager,
            )
        })
    });
    let screen_ids = owned_screen_ids.unwrap_or_else(|| {
        with_tactical_view_ref(|view| {
            view.iterate_drawables_in_region(
                Some((
                    IPoint2::new(0, 0),
                    IPoint2::new(view.width(), view.height()),
                )),
                &mut |x, y| window_query(x, y, ui),
            )
        })
    });
    let on_screen: Vec<ObjectID> = selected
        .iter()
        .copied()
        .filter(|id| screen_ids.iter().any(|sid| *sid == *id))
        .collect();
    let mut chosen = if !on_screen.is_empty() {
        ui.message(&GameText::fetch("GUI:SelectedAcrossScreen"));
        on_screen
    } else if !selected.is_empty() {
        ui.message(&GameText::fetch("GUI:SelectedAcrossMap"));
        selected
    } else {
        selected
    };

    if max_select > 0 && chosen.len() > max_select as usize {
        chosen.truncate(max_select as usize);
        let label = GameText::fetch("GUI:MaxSelectionSize");
        ui.message(
            &label
                .replace("%d", &max_select.to_string())
                .replace("%i", &max_select.to_string()),
        );
    }
    chosen
}

/// Crate/command-translator entry: apply select-all and emit MSG_CREATE_SELECTED_GROUP.
pub fn select_all_units_by_type(
    aircraft_only: bool,
    window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> Vec<crate::message_stream::game_message::GameMessageType> {
    use crate::message_stream::game_message::GameMessageType;

    let selected = collect_select_all_unit_ids(aircraft_only, window_query, ui);
    let local_player = ui.local_player_id();
    if local_player >= 0 {
        if let Some(port) = InGameUI::selection_port(ui) {
            let create_new = port
                .selected_objects(local_player)
                .map(|ids| ids.is_empty())
                .unwrap_or(true);
            if !selected.is_empty() {
                let _ = port.select_objects(local_player, selected.clone(), SelectionType::Add);
            }
            if selected.is_empty() {
                return Vec::new();
            }
            return vec![GameMessageType::CreateSelectedGroup(create_new, selected)];
        }
        // Ownerless compatibility harness: preserve the legacy active-world lookup.
        let __arc_bind = get_selection_manager();
        if let Ok(mut manager) = __arc_bind.write() {
            if let Some(selection) = manager.get_player_selection(local_player) {
                let create_new = selection.get_selected_objects().is_empty();
                if !selected.is_empty() {
                    selection.select_objects(selected.clone(), SelectionType::Add);
                }
                if selected.is_empty() {
                    return Vec::new();
                }
                return vec![GameMessageType::CreateSelectedGroup(create_new, selected)];
            }
        }
    }
    if selected.is_empty() {
        Vec::new()
    } else {
        vec![GameMessageType::CreateSelectedGroup(true, selected)]
    }
}
