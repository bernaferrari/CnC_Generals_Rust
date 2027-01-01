//! Control group (hotkey squad 0-9) creation, selection, addition, and view focus.

use log::debug;

use gamelogic::helpers::TheGameLogic;
use gamelogic::player::player_list;

use crate::display::view::{Point3, with_tactical_view};
use crate::message_stream::game_message::{GameMessageType, ObjectID};

use super::{CONTROL_GROUP_DOUBLE_TAP_FRAMES, SelectionTranslator};

impl SelectionTranslator {
    fn exact_control_group_live_objects(
        group: u8,
        ui: &crate::message_stream::ReceivingUi<'_>,
    ) -> Option<Vec<ObjectID>> {
        let port = Self::exact_selection_port(ui)?;
        Some(
            port.player_hotkey_squad_live_objects(ui.local_player_id(), group as i32)
                .unwrap_or_default(),
        )
    }

    /// C++ `Player::processCreateTeamGameMessage` leftover `m_squads` / Squad xfer.
    fn write_leftover_player_create_team(group: u8, object_ids: &[ObjectID]) {
        let __arc_bind = player_list();
        let Ok(list) = __arc_bind.read() else { return; };
        let Some(player_arc) = list.get_local_player().cloned() else { return; };
        drop(list);
        let Ok(mut player) = player_arc.write() else { return; };
        player.process_create_team_game_message(group as i32, object_ids);
    }

    /// C++ `Player::processSelectTeamGameMessage` / `processAddTeamGameMessage`.
    fn write_leftover_player_select_team(group: u8, add: bool) {
        let __arc_bind = player_list();
        let Ok(list) = __arc_bind.read() else { return; };
        let Some(player_arc) = list.get_local_player().cloned() else { return; };
        drop(list);
        let Ok(mut player) = player_arc.write() else { return; };
        if add {
            player.process_add_team_game_message(group as i32);
        } else {
            player.process_select_team_game_message(group as i32);
        }
    }

    /// C++ `Squad::getLiveObjects` → `Object::isSelectable`. Not `CanSelectDrawable`
    /// (no contained / MASKED peel). Missing leftover objects stay live so the
    /// host registry can own garrisoned/transported riders.
    fn leftover_squad_member_is_live(object_id: ObjectID) -> bool {
        let Some(obj) = TheGameLogic::find_object_by_id(object_id) else {
            return true;
        };
        obj.try_read()
            .map(|guard| guard.is_selectable())
            .unwrap_or(true)
    }

    /// C++ SELECT_TEAM: `obj->getControllingPlayer() == player`.
    fn leftover_squad_member_is_local(object_id: ObjectID) -> bool {
        let Some(obj) = TheGameLogic::find_object_by_id(object_id) else {
            return true;
        };
        obj.try_read()
            .map(|guard| guard.is_locally_controlled())
            .unwrap_or(true)
    }

    /// Handle control group creation (Ctrl+0-9)
    /// Port of C++ MSG_META_CREATE_TEAM0-9 from SelectionXlat.cpp:1031-1060
    pub(super) fn handle_create_control_group(
        &mut self,
        group: u8,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        if group < 10 {
            debug!("Creating control group {}", group);

            // Assign selected items to a group.
            // C++ SelectionXlat.cpp:1051-1058 iterates the client drawable
            // linked list in creation order — not selection order — keeping
            // only drawables that are selected and locally controlled, so
            // recall ordering, double-tap camera target, and command source
            // scanning match across peers.
            let drawables = self.collect_drawables(ui);
            let mut selected: Vec<_> = drawables
                .iter()
                .filter(|d| d.is_local_controlled && self.current_selection.contains(&d.object_id))
                .map(|d| d.object_id)
                .collect();
            // Harness residual: the fallback registries are filtered pick
            // lists rather than the full C++ drawable list, so selected ids
            // with no drawable entry keep their prior inclusion — ordered
            // deterministically by ascending id (creation order).
            let mut leftovers: Vec<_> = self
                .current_selection
                .iter()
                .copied()
                .filter(|id| !drawables.iter().any(|d| d.object_id == *id))
                .collect();
            leftovers.sort_unstable();
            selected.extend(leftovers);
            // C++ Player::processCreateTeamGameMessage evicts each object from every other squad.
            for (index, members) in self.control_groups.iter_mut().enumerate() {
                if index == group as usize {
                    continue;
                }
                members.retain(|id| !selected.contains(id));
            }
            self.control_groups[group as usize] = selected.clone();
            if let Some(port) = Self::exact_selection_port(ui) {
                // Exact-world production: C++ Player::processCreateTeamGameMessage
                // runs against the receiving world's local player/squads. The
                // ownerless write below remains only for harnesses with no bound world.
                let _ = port.create_player_hotkey_squad(
                    ui.local_player_id(),
                    group as i32,
                    &selected,
                );
            } else {
                Self::write_leftover_player_create_team(group, &selected);
            }

            messages.push(GameMessageType::CreateTeamSlot(group));
        }

        messages
    }

    /// Handle control group selection (0-9)
    /// Port of C++ MSG_META_SELECT_TEAM0-9 from SelectionXlat.cpp:1063-1134
    pub(super) fn handle_select_control_group(
        &mut self,
        group: u8,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        if group < 10 {
            debug!("Selecting control group {}", group);

            let exact_port = Self::exact_selection_port(ui);
            let now = exact_port
                .as_ref()
                .map(|port| {
                    generals_presentation::client_ports::ClientSelectionStatePort::logic_frame(port)
                })
                .unwrap_or_else(TheGameLogic::get_frame);
            if self.last_group_sel_time == 0 {
                self.last_group_sel_time = now;
            }

            // C++ SelectionXlat.cpp:1086-1103 — double-tap jumps the camera
            if now.saturating_sub(self.last_group_sel_time) < CONTROL_GROUP_DOUBLE_TAP_FRAMES
                && group as i32 == self.last_group_sel_group
            {
                debug!("Double-tap select control group {}", group);
                self.look_at_control_group(group, ui);
            } else {
                self.deselect_all();

                let mut selected_ids = Vec::new();
                let exact_group = exact_port.as_ref().and_then(|port| {
                    port.player_hotkey_squad_live_objects(ui.local_player_id(), group as i32)
                });
                let group_ids = exact_group.clone().unwrap_or_else(|| {
                    if exact_port.is_some() {
                        Vec::new()
                    } else {
                        self.control_groups[group as usize].clone()
                    }
                });
                let exact_drawables = exact_port.as_ref().map(|_| self.collect_drawables(ui));
                for object_id in group_ids {
                    if exact_port.is_some() {
                        let controlled = exact_drawables
                            .as_ref()
                            .and_then(|drawables| {
                                drawables.iter().find(|drawable| drawable.object_id == object_id)
                            })
                            .map(|drawable| drawable.is_local_controlled)
                            .unwrap_or(false);
                        if !controlled {
                            continue;
                        }
                    } else {
                        if !Self::leftover_squad_member_is_live(object_id) {
                            continue;
                        }
                        if !Self::leftover_squad_member_is_local(object_id) {
                            continue;
                        }
                    }
                    if self.selection_limit_reached(ui) {
                        self.warn_selection_limit_once(ui);
                        break;
                    }
                    if self.current_selection.insert(object_id) {
                        selected_ids.push(object_id);
                    }
                }
                if !selected_ids.is_empty() {
                    messages.push(GameMessageType::CreateSelectedGroup(true, selected_ids));
                } else {
                    messages.push(GameMessageType::CreateSelectedGroup(true, Vec::new()));
                }
                messages.push(GameMessageType::SelectTeamSlot(group));
                if let Some(port) = exact_port.as_ref() {
                    let _ = port.process_player_hotkey_squad_selection(
                        ui.local_player_id(),
                        group as i32,
                        false,
                    );
                } else {
                    Self::write_leftover_player_select_team(group, false);
                }
                if let Some(msg) = messages.first() {
                    crate::message_stream::translators::play_voice_for_command(
                        self.current_selection.iter().copied(),
                        msg,
                        ui,
                    );
                }
            }

            self.last_group_sel_time = now;
            self.last_group_sel_group = group as i32;
        }

        messages
    }

    /// Handle adding a control group to current selection (Shift+0-9)
    /// Port of C++ MSG_META_ADD_TEAM0-9 from SelectionXlat.cpp:1136-1214
    pub(super) fn handle_add_control_group(
        &mut self,
        group: u8,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        if group >= 10 {
            return messages;
        }

        debug!("Adding control group {} to selection", group);

        let exact_port = Self::exact_selection_port(ui);
        let now = exact_port
            .as_ref()
            .map(|port| {
                generals_presentation::client_ports::ClientSelectionStatePort::logic_frame(port)
            })
            .unwrap_or_else(TheGameLogic::get_frame);
        if self.last_group_sel_time == 0 {
            self.last_group_sel_time = now;
        }
        if now.saturating_sub(self.last_group_sel_time) < CONTROL_GROUP_DOUBLE_TAP_FRAMES
            && group as i32 == self.last_group_sel_group
        {
            self.look_at_control_group(group, ui);
            self.last_group_sel_time = now;
            self.last_group_sel_group = group as i32;
            return messages;
        }

        // If a structure is selected, clear selection before adding (C++ exploit guard).
        let drawables = self.collect_drawables(ui);
        let has_structure_selected = self.current_selection.iter().any(|id| {
            drawables
                .iter()
                .find(|d| d.object_id == *id)
                .is_some_and(|d| d.is_structure)
        });
        if has_structure_selected {
            self.deselect_all();
        }

        let mut added = Vec::new();
        let exact_group = exact_port.as_ref().and_then(|port| {
            port.player_hotkey_squad_live_objects(ui.local_player_id(), group as i32)
        });
        let group_ids = exact_group.unwrap_or_else(|| {
            if exact_port.is_some() {
                Vec::new()
            } else {
                self.control_groups[group as usize].clone()
            }
        });
        for object_id in group_ids {
            if exact_port.is_none() && !Self::leftover_squad_member_is_live(object_id) {
                continue;
            }
            if self.selection_limit_reached(ui) {
                self.warn_selection_limit_once(ui);
                break;
            }
            if self.current_selection.insert(object_id) {
                added.push(object_id);
            }
        }

        if !added.is_empty() {
            messages.push(GameMessageType::CreateSelectedGroup(false, added));
        }
        messages.push(GameMessageType::AddTeamSlot(group));
        if let Some(port) = exact_port.as_ref() {
            let _ = port.process_player_hotkey_squad_selection(
                ui.local_player_id(),
                group as i32,
                true,
            );
        } else {
            Self::write_leftover_player_select_team(group, true);
        }

        self.last_group_sel_time = now;
        self.last_group_sel_group = group as i32;

        messages
    }

    /// Handle view-only control group hotkeys (Alt+0-9 in retail bindings).
    /// Matches C++ MSG_META_VIEW_TEAM0-9: `if (group >= 1 && group <= 10)`.
    /// VIEW_TEAM0 is a silent no-op; `getHotkeySquad(10)` is NULL.
    pub(super) fn handle_view_control_group(
        &self,
        group: u8,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) {
        if group < 1 || group > 9 {
            return;
        }
        self.look_at_control_group(group, ui);
    }

    /// Center the tactical view on the last live object in a hotkey squad.
    /// C++ `TheTacticalView->lookAt(objlist[numObjs-1]->getDrawable()->getPosition())`.
    fn look_at_control_group(&self, group: u8, ui: &mut crate::message_stream::ReceivingUi<'_>) {
        if group >= 10 {
            return;
        }

        let drawables = self.collect_drawables(ui);
        let exact_group = Self::exact_control_group_live_objects(group, ui);
        let local_group;
        let group_ids: &[ObjectID] = if let Some(exact) = exact_group.as_ref() {
            exact
        } else {
            local_group = self.control_groups[group as usize].clone();
            &local_group
        };
        let last_live = group_ids
            .iter()
            .rev()
            .find_map(|id| {
                drawables
                    .iter()
                    .find(|drawable| drawable.object_id == *id && !drawable.is_dead)
            });
        let Some(drawable) = last_live else {
            return;
        };

        let target = Point3::new(
            drawable.position.x,
            drawable.position.y,
            drawable.position.z,
        );
        with_tactical_view(|view| view.look_at(&target));
    }
}
