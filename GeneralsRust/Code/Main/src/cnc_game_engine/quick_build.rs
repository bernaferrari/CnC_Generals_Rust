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
        // Check the once-per-session flag before formatting physical keys.
        // These come from the active settings, never an unaccepted draft.
        const PLACEMENT: u8 = 1;
        const GROUP: u8 = 2;
        const TRAIN: u8 = 4;
        const COPY: u8 = 8;
        const ROUTE: u8 = 16;
        let bit = if self.pending_structure_placement.is_some() {
            PLACEMENT
        } else if self.selected_objects.len() > 1 {
            GROUP
        } else if unit.is_structure && unit.can_produce {
            TRAIN
        } else if super::ui_commands::object_is_construct_builder(unit) {
            COPY
        } else if unit.is_mobile {
            ROUTE
        } else {
            return;
        };
        let Some(host) = self
            .gpui_menu
            .as_mut()
            .filter(|h| h.hud_enabled && h.tips_seen & bit == 0)
        else {
            return;
        };
        host.tips_seen |= bit;
        let text = match bit {
            PLACEMENT => {
                let rotate = host.active_build_shortcuts().rotate;
                format!(
                    "Drag to rotate or tap {rotate} for a quarter turn. Hold Shift to keep placing."
                )
            }
            GROUP
                if self.use_alternate_mouse
                    && self
                        .selected_objects
                        .iter()
                        .filter(|&&id| {
                            super::modern_orders::FormationDrag::eligible(&self.game_logic, id)
                                .is_some()
                        })
                        .nth(1)
                        .is_some() =>
            {
                "Alt + right drag on open ground to form ranks. Release to move.".into()
            }
            GROUP => "Ctrl + 1 saves this group. Double-tap 1 to find it again.".into(),
            TRAIN => {
                "Shift-click a unit to train five. Hover over your cash to see all queues.".into()
            }
            COPY => {
                let copy = host.active_build_shortcuts().copy_chord();
                format!(
                    "Hover over your building and press {copy} to place another with an idle builder."
                )
            }
            _ => "Hold Shift while giving orders to queue a route.".into(),
        };
        self.host_push_info_message(&text);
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
        self.arm_planned_build(template, facing, self.mouse_world_position);
        true
    }

    pub(super) fn arm_planned_build(
        &mut self,
        template: String,
        facing: f32,
        position: glam::Vec3,
    ) -> bool {
        if !self.modern_camera_enabled() || self.live_multiplayer.is_some() || !position.is_finite() || !facing.is_finite() {
            return false;
        }
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        if self
            .game_logic
            .human_control_bar_buildable_hidden(&template)
        {
            self.host_push_info_message("This structure is unavailable in this mission.");
            return false;
        }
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
            return false;
        };
        let builder = worker.id;
        let player = frame.local_player_id;
        let can_make = self.game_logic.can_make_unit_for_place(builder, &template);
        if self.report_placement_can_make_failure(can_make) {
            return false;
        }
        self.host_set_selection(player, vec![builder]);
        self.begin_structure_placement_from_ui_for_source(&template, builder);
        self.apply_structure_placement_angle(facing);
        self.sync_pending_structure_placement_cursor();
        self.pending_structure_placement.is_some()
    }
}
