//! Sample an owned building without changing camera, spending money, or
//! replacing a pending order. Placement is the same action as its command card.
use super::CnCGameEngine;
use crate::game_logic::GameMode;

impl CnCGameEngine {
    pub(super) fn offer_context_tip(&mut self) {
        if self.current_state != super::GameState::InGame
            || self.modern_setting("ModernTips", 0) == 0
            || self.presentation_or_boot_in_replay_game()
            || self.game_logic.cinematic_letterbox()
            || self.game_paused
            || self.live_multiplayer.is_some()
            || !self.lookat_input_enabled()
        {
            return;
        }
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let Some(id) = self.selected_objects.first() else {
            return;
        };
        let Some(unit) = frame
            .objects
            .iter()
            .find(|o| o.id == *id && frame.is_owned_by_local(o))
        else {
            return;
        };
        let (bit, text) = if self.pending_structure_placement.is_some() {
            (1, "Drag to rotate. Hold Shift to place another building.")
        } else if self.selected_objects.len() > 1 {
            (
                2,
                "Ctrl + 1 saves this group. Double-tap 1 to find it again.",
            )
        } else if unit.is_structure && unit.can_produce {
            (
                4,
                "Shift-click a unit to train five. Hover over your cash to see all queues.",
            )
        } else if super::ui_commands::object_is_construct_builder(unit) {
            (
                8,
                "Hover over your own building and use the copy shortcut to place another.",
            )
        } else if unit.is_mobile {
            (16, "Hold Shift while giving orders to queue a route.")
        } else {
            return;
        };
        if let Some(host) = self
            .gpui_menu
            .as_mut()
            .filter(|h| h.hud_enabled && h.tips_seen & bit == 0)
        {
            host.tips_seen |= bit;
            self.host_push_info_message(text);
        }
    }

    pub(super) fn pick_construction(&mut self) -> bool {
        if !self.modern_camera_enabled()
            || self.live_multiplayer.is_some()
            || !matches!(
                self.game_logic.game_mode(),
                GameMode::Skirmish | GameMode::SinglePlayer
            )
            || self.presentation_or_boot_in_replay_game()
        {
            return false;
        }
        if self.pending_structure_placement.is_some() {
            self.cancel_structure_placement_from_ui();
            return true;
        }
        if self.pending_map_command.is_some()
            || self
                .game_client
                .in_game_ui_subsystem()
                .is_some_and(|ui| ui.is_in_attack_move_to_mode())
        {
            return false;
        }
        let Some(id) = self.host_pick_hover_object_at_cursor() else {
            return false;
        };
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        let Some(building) = frame.objects.iter().find(|o| {
            o.id == id && o.is_structure && !o.destroyed && !o.sold && frame.is_owned_by_local(o)
        }) else {
            return false;
        };
        let template = building.template_name.clone();
        let facing = building.orientation;
        if self
            .game_logic
            .human_control_bar_buildable_hidden(&template)
        {
            self.host_push_info_message("This structure is unavailable in this mission.");
            return true;
        }
        let position = self.mouse_world_position;
        let mut workers = frame
            .objects
            .iter()
            .filter(|worker| {
                worker.contained_by.is_none()
                    && super::selection::modern_idle_builder(frame, worker)
            })
            .collect::<Vec<_>>();
        workers.sort_by(|a, b| {
            a.position
                .distance_squared(position)
                .total_cmp(&b.position.distance_squared(position))
                .then(a.id.0.cmp(&b.id.0))
        });
        let Some(worker) = workers.into_iter().find(|worker| {
            self.game_logic.get_object(worker.id).is_some_and(|obj| {
                self.game_logic
                    .receiving_build_authorized(obj, &template, "DOZER_CONSTRUCT")
                    == Some(true)
            })
        }) else {
            self.host_push_info_message("No idle builder can construct this building.");
            return true;
        };
        let builder = worker.id;
        let player = frame.local_player_id;
        let can_make = self.game_logic.can_make_unit_for_place(builder, &template);
        if self.report_placement_can_make_failure(can_make) {
            return true;
        }
        self.host_set_selection(player, vec![builder]);
        self.begin_structure_placement_from_ui_for_source(&template, builder);
        self.apply_structure_placement_angle(facing);
        self.sync_pending_structure_placement_cursor();
        true
    }
}
