//! Pointer click, drag-box, double-click, right-click, and context short-circuit handling.

use log::debug;

use crate::ClientInstant as Instant;
use crate::input::KeyModifiers;
use crate::message_stream::game_message::{Coord3D, GameMessageType, ICoord2D, IRegion2D};

use super::selectable::{KINDOF_INFANTRY, SelectableDrawable, is_alternate_mouse_enabled};
use super::{DRAG_TOLERANCE, DRAG_TOLERANCE_3D, DRAG_TOLERANCE_MS, SelectionTranslator};

impl SelectionTranslator {
    fn current_selection_context_counts(
        &self,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> (usize, usize, usize) {
        let mut mine = 0usize;
        let mut other = 0usize;
        let mut mine_infantry = 0usize;

        for drawable in self.collect_drawables(ui) {
            if !self.current_selection.contains(&drawable.object_id) {
                continue;
            }

            if drawable.is_local_controlled {
                mine += 1;
                if drawable.has_kindof(KINDOF_INFANTRY) {
                    mine_infantry += 1;
                }
            } else {
                other += 1;
            }
        }

        (mine, other, mine_infantry)
    }

    pub(super) fn should_short_circuit_selection_for_context_command(
        &self,
        clicked: &SelectableDrawable,
        selection_is_point: bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> bool {
        if ui.is_in_force_attack_mode()
            || ui.is_in_force_move_to_mode()
            || is_alternate_mouse_enabled()
        {
            return false;
        }

        let (current_mine, current_other, current_mine_infantry) =
            self.current_selection_context_counts(ui);
        if current_other > 0 || current_mine == 0 {
            return false;
        }

        if clicked.is_garrisonable_building {
            return current_mine_infantry > 0 || selection_is_point;
        }

        if clicked.is_crate && selection_is_point {
            return true;
        }

        if clicked.is_local_controlled {
            return selection_is_point && !ui.is_in_prefer_selection_mode();
        }

        selection_is_point
    }

    /// Check if mouse click was within drag tolerance
    /// Port of C++ Mouse::isClick() from Mouse.cpp:372-388
    #[cfg(test)]
    pub(super) fn is_click(
        &self,
        anchor: &ICoord2D,
        dest: &ICoord2D,
        previous_time: Instant,
        current_time: Instant,
    ) -> bool {
        let delta_x = (anchor.x - dest.x).abs();
        let delta_y = (anchor.y - dest.y).abs();
        let duration = current_time.duration_since(previous_time);

        // Check if mouse hasn't moved further than tolerance distance
        // or the click took less than tolerance duration
        // Matches C++ Mouse.cpp:381-386
        if delta_x > DRAG_TOLERANCE
            || delta_y > DRAG_TOLERANCE
            || duration.as_millis() > DRAG_TOLERANCE_MS as u128
        {
            return false;
        }

        true
    }

    /// Handle left mouse button down
    /// Port of C++ MSG_RAW_MOUSE_LEFT_BUTTON_DOWN from SelectionXlat.cpp:893-899
    pub(super) fn handle_left_button_down(&mut self, position: ICoord2D) {
        // Cannot actually start area selection yet - have to wait for cursor to move a bit
        // Matches C++ SelectionXlat.cpp:895-897
        self.left_mouse_button_is_down = true;
        self.select_feedback_anchor = position;
    }

    /// Handle mouse position updates
    /// Port of C++ MSG_RAW_MOUSE_POSITION from SelectionXlat.cpp:383-450
    pub(super) fn handle_mouse_position(
        &mut self,
        position: ICoord2D,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) {
        if self.left_mouse_button_is_down {
            let delta_x = (position.x - self.select_feedback_anchor.x).abs();
            let delta_y = (position.y - self.select_feedback_anchor.y).abs();

            // If mouse has moved while left button is down, begin drag selection
            // Matches C++ SelectionXlat.cpp:399-408
            if (delta_x > DRAG_TOLERANCE || delta_y > DRAG_TOLERANCE) && !self.drag_selecting {
                self.drag_selecting = true;
                ui.set_selecting(true);
                debug!(
                    "Started drag selection at {:?}",
                    self.select_feedback_anchor
                );
            }

            // Create "hint" messages defining selection region under construction
            // Matches C++ SelectionXlat.cpp:410-420
            if self.drag_selecting {
                // Would create MSG_AREA_SELECTION_HINT here in full implementation
                debug!(
                    "Drag selecting: {:?} to {:?}",
                    self.select_feedback_anchor, position
                );
            }
        }
    }

    /// Handle left mouse button up (click or drag selection)
    /// Port of C++ MSG_RAW_MOUSE_LEFT_BUTTON_UP from SelectionXlat.cpp:905-950
    pub(super) fn handle_left_button_up(
        &mut self,
        position: ICoord2D,
        modifiers: KeyModifiers,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        self.left_mouse_button_is_down = false;

        if self.drag_selecting {
            // Stop drag selecting
            // Matches C++ SelectionXlat.cpp:909-915
            self.drag_selecting = false;
            ui.set_selecting(false);
            debug!("Ended drag selection");

            let region = self.build_region(&self.select_feedback_anchor, &position);
            // C++ emits MSG_AREA_SELECTION here and resolves selection in that path.
            messages.push(GameMessageType::AreaSelection(region));
        } else {
            ui.set_selecting(false);
            // Raw left-up only resolves selection on the higher-level click path now.
            // Preserve the C++ alternate-mouse blank-click deselect behavior here, and
            // otherwise forward a click message so selection and context-command guards
            // happen in the click pipeline.
            let pending_command_active = ui.get_pending_command().is_some();
            let pending_place_source_object_id = ui.get_pending_place_source_object_id();
            let is_blank_click = modifiers.bits() == 0;
            let use_alternate_mouse = is_alternate_mouse_enabled();
            let prevent_deselect_for_one_click =
                ui.get_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click();

            if is_blank_click
                && !pending_command_active
                && use_alternate_mouse
                && pending_place_source_object_id == 0
            {
                if prevent_deselect_for_one_click {
                    ui.set_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(
                        false,
                    );
                } else if !self.current_selection.is_empty() {
                    self.deselect_all();
                    messages.push(GameMessageType::CreateSelectedGroup(true, Vec::new()));
                }
            } else {
                messages.push(GameMessageType::MouseLeftClick(
                    IRegion2D {
                        x: position.x,
                        y: position.y,
                        width: 0,
                        height: 0,
                    },
                    modifiers.bits() as u32,
                ));
            }
        }

        messages
    }

    /// Handle high-level left click selection.
    /// Mirrors C++ MSG_MOUSE_LEFT_CLICK from SelectionXlat.cpp:575-646.
    pub(super) fn handle_mouse_left_click(
        &mut self,
        region: IRegion2D,
        modifiers: KeyModifiers,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        if region.width != 0 || region.height != 0 {
            return messages;
        }

        if ui.is_quit_menu_visible() {
            return messages;
        }

        if ui.get_pending_command().is_some() {
            return messages;
        }

        let Some(clicked) = self.find_drawable_at_position(
            &ICoord2D {
                x: region.x,
                y: region.y,
            },
            window_query,
            ui,
        ) else {
            return messages;
        };

        // C++ SelectionXlat short-circuits to context-command handling before committing a
        // selection change when the click target can drive a command for the current selection.
        if self.should_short_circuit_selection_for_context_command(&clicked, true, ui) {
            return messages;
        }

        let add_to_group =
            modifiers.contains(KeyModifiers::SHIFT) || ui.is_in_prefer_selection_mode();

        if add_to_group && self.current_selection.contains(&clicked.object_id) {
            self.current_selection.remove(&clicked.object_id);
            messages.push(GameMessageType::RemoveFromSelectedGroup(vec![
                clicked.object_id,
            ]));
            return messages;
        }

        if !add_to_group {
            self.deselect_all();
        }

        if !self.selection_limit_reached(ui) && self.current_selection.insert(clicked.object_id) {
            messages.push(GameMessageType::CreateSelectedGroup(
                !add_to_group,
                vec![clicked.object_id],
            ));
        } else if self.selection_limit_reached(ui) {
            self.warn_selection_limit_once(ui);
        }

        messages
    }

    /// Handle right mouse button down
    /// Port of C++ MSG_RAW_MOUSE_RIGHT_BUTTON_DOWN from SelectionXlat.cpp:953-964
    pub(super) fn handle_right_button_down(
        &mut self,
        position: ICoord2D,
        time: u32,
        camera_position: Coord3D,
    ) {
        // Track position for click detection
        // Matches C++ SelectionXlat.cpp:959-961
        self.deselect_feedback_anchor = position;
        self.right_button_down_time_ms = time;
        self.deselect_down_camera_position = camera_position;
    }

    /// Handle right mouse button up
    /// Port of C++ MSG_RAW_MOUSE_RIGHT_BUTTON_UP from SelectionXlat.cpp:966-1028
    pub(super) fn handle_right_button_up(
        &mut self,
        position: ICoord2D,
        time: u32,
        camera_position: Coord3D,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        let delta_x = (self.deselect_feedback_anchor.x - position.x).abs();
        let delta_y = (self.deselect_feedback_anchor.y - position.y).abs();

        // Calculate camera movement
        // Matches C++ SelectionXlat.cpp:973-974
        let camera_delta = Coord3D {
            x: camera_position.x - self.deselect_down_camera_position.x,
            y: camera_position.y - self.deselect_down_camera_position.y,
            z: camera_position.z - self.deselect_down_camera_position.z,
        };
        let camera_distance = (camera_delta.x * camera_delta.x
            + camera_delta.y * camera_delta.y
            + camera_delta.z * camera_delta.z)
            .sqrt();

        // Check if this was a click or drag
        // Matches C++ SelectionXlat.cpp:982-1000
        let mut is_click = true;

        if delta_x > DRAG_TOLERANCE || delta_y > DRAG_TOLERANCE {
            is_click = false;
        }

        if time.wrapping_sub(self.right_button_down_time_ms) as u64 > DRAG_TOLERANCE_MS {
            is_click = false;
        }

        if camera_distance > DRAG_TOLERANCE_3D {
            is_click = false;
        }

        // Right click behavior (not right drag)
        // Matches C++ SelectionXlat.cpp:1002-1025
        if is_click {
            if ui.get_pending_command().is_some() {
                // Cancel GUI command mode and do not touch selection.
                ui.clear_pending_command();
                ui.set_scrolling(false);
                return messages;
            }

            let use_alternate_mouse = is_alternate_mouse_enabled();
            let pending_place_source_object_id = ui.get_pending_place_source_object_id();

            if (!use_alternate_mouse || pending_place_source_object_id != 0)
                && !self.current_selection.is_empty()
            {
                self.deselect_all();
                messages.push(GameMessageType::CreateSelectedGroup(true, Vec::new()));
            }
        }

        messages
    }

    /// Handle double-click selection
    /// Port of C++ MSG_MOUSE_LEFT_DOUBLE_CLICK from SelectionXlat.cpp:453-522
    pub(super) fn handle_double_click(
        &mut self,
        position: ICoord2D,
        modifiers: KeyModifiers,
        window_query: &mut dyn FnMut(i32, i32, &mut crate::message_stream::ReceivingUi<'_>) -> bool,
        ui: &mut crate::message_stream::ReceivingUi<'_>,
    ) -> Vec<GameMessageType> {
        let mut messages = Vec::new();

        if ui.is_quit_menu_visible() || ui.get_pending_command().is_some() {
            return messages;
        }

        if ui.is_in_force_attack_mode() {
            return messages;
        }

        // Double-click selects all units of same type
        // Matches C++ SelectionXlat.cpp:458-520

        // Find drawable at click position
        if let Some(clicked_drawable) = self.find_drawable_at_position(&position, window_query, ui)
        {
            if !clicked_drawable.is_mass_selectable() {
                return messages;
            }

            // C++ SelectionXlat.cpp:480-483: the picked object must be locally
            // controlled or the double click propagates without selecting.
            if !clicked_drawable.is_local_controlled {
                return messages;
            }

            // Select all matching units
            // Matches C++ SelectionXlat.cpp:488-501
            let select_across_map = modifiers.contains(KeyModifiers::ALT);
            // C++ snapshots the current selection in prefer-selection mode
            // and re-adds it after the match pass (SelectionXlat.cpp:486-517);
            // the single-click residual models both that snapshot and SHIFT
            // as add-to-group, so the double-click path follows it.
            let add_to_group =
                modifiers.contains(KeyModifiers::SHIFT) || ui.is_in_prefer_selection_mode();

            let matching = if select_across_map {
                self.collect_matching_across_map(clicked_drawable.object_id, window_query, ui)
            } else {
                self.collect_matching_across_screen(clicked_drawable.object_id, window_query, ui)
            };

            if !add_to_group {
                self.deselect_all();
            }

            let mut added = Vec::new();
            // C++ `selectSingleDrawableWithoutSound(picked)`: the picked unit
            // is selected first even when no similar unit matches.
            if self.current_selection.insert(clicked_drawable.object_id) {
                added.push(clicked_drawable.object_id);
            }
            for id in matching {
                if self.selection_limit_reached(ui) {
                    self.warn_selection_limit_once(ui);
                    break;
                }
                if self.current_selection.insert(id) {
                    added.push(id);
                }
            }

            if !added.is_empty() {
                // C++ selectMatchingAcrossRegion posts MSG_CREATE_SELECTED_GROUP_NO_SOUND.
                messages.push(GameMessageType::CreateSelectedGroupNoSound(
                    !add_to_group,
                    added,
                ));
            }
        }

        messages
    }

    /// Build a rectangular region from two points
    /// Matches C++ buildRegion() helper function
    pub(super) fn build_region(&self, anchor: &ICoord2D, point: &ICoord2D) -> IRegion2D {
        let min_x = anchor.x.min(point.x);
        let min_y = anchor.y.min(point.y);
        let max_x = anchor.x.max(point.x);
        let max_y = anchor.y.max(point.y);

        IRegion2D {
            x: min_x,
            y: min_y,
            width: max_x - min_x,
            height: max_y - min_y,
        }
    }
}
