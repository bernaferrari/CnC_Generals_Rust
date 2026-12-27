#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

/// Ground-plane median keeps a distant scout from pulling the camera away
/// from the squad. Anchor on a real member even when two wings split evenly.
fn modern_group_center(mut points: Vec<glam::Vec3>, radius: f32) -> Option<glam::Vec3> {
    points.retain(|point| point.is_finite());
    let n = points.len();
    if n == 0 {
        return None;
    }
    points.sort_unstable_by(|a, b| a.x.total_cmp(&b.x));
    let x = (points[(n - 1) / 2].x + points[n / 2].x) * 0.5;
    points.sort_unstable_by(|a, b| a.z.total_cmp(&b.z).then(a.x.total_cmp(&b.x)));
    let z = (points[(n - 1) / 2].z + points[n / 2].z) * 0.5;
    let ground = |p: &glam::Vec3| glam::Vec2::new(p.x, p.z);
    let distance = |p: &glam::Vec3| ground(p).distance_squared(glam::Vec2::new(x, z));
    let anchor = points.iter().min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
    let mut center = *anchor;
    let mut count = 0;
    for p in &points {
        if ground(p).distance_squared(ground(anchor)) <= radius * radius {
            count += 1;
            center += (*p - center) / count as f32;
        }
    }
    Some(center)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ControlGroupAction {
    Assign,
    Reinforce,
    AddToSelection,
    View,
    Select,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProductionCancel {
    Head,
    All,
}

/// Shift queues orders. Holding it during Delete must leave the selection
/// and its queues intact, including while Ctrl is also down.
fn delete_shortcut(ctrl: bool, shift: bool) -> Option<ProductionCancel> {
    match (ctrl, shift) {
        (_, true) => None,
        (true, false) => Some(ProductionCancel::All),
        (false, false) => Some(ProductionCancel::Head),
    }
}

fn control_group_action(modern: bool, ctrl: bool, shift: bool, alt: bool) -> ControlGroupAction {
    match (ctrl, shift, alt) {
        (true, true, false) if modern => ControlGroupAction::Reinforce,
        (true, _, _) => ControlGroupAction::Assign,
        (false, true, _) => ControlGroupAction::AddToSelection,
        (false, false, true) => ControlGroupAction::View,
        (false, false, false) => ControlGroupAction::Select,
    }
}

/// Ctrl+digit on a deliberately empty selection clears the slot. Inspecting
/// an enemy or losing the last selectable member must not erase a squad.
fn modern_group_assignment(
    frame: &crate::presentation_frame::PresentationFrame,
    selected: &[ObjectId],
) -> Option<Vec<ObjectId>> {
    let members = super::selection::modern_group_members(frame, selected);
    (selected.is_empty() || !members.is_empty()).then_some(members)
}

#[derive(Debug, PartialEq, Eq)]
enum GroupRecall {
    Unavailable,
    Focus(Vec<ObjectId>),
    SelectMembers(Vec<ObjectId>),
    SelectTeam,
}

fn modern_group_recall(
    frame: &crate::presentation_frame::PresentationFrame,
    stored: &[ObjectId],
    selected: &[ObjectId],
    double_tap: bool,
) -> GroupRecall {
    let members = super::selection::modern_group_members(frame, stored);
    if members.is_empty() {
        GroupRecall::Unavailable
    } else if double_tap && members == selected {
        // A different shortcut can change selection between two taps.
        GroupRecall::Focus(members)
    } else if members != stored {
        // Keep the squad itself intact so passengers rejoin after unloading.
        GroupRecall::SelectMembers(members)
    } else {
        GroupRecall::SelectTeam
    }
}

impl CnCGameEngine {
    /// Apply the CommandMap CREATE/SELECT/ADD/VIEW_TEAM action for a physical
    /// number-row key.  The caller deliberately resolves the group from the
    /// physical key rather than its layout-dependent logical character.
    pub(super) fn handle_control_group_hotkey(&mut self, group_num: u8) {
        let ctrl_down = self.keys_pressed.contains(&Key::Named(NamedKey::Control));
        let shift_down = self.keys_pressed.contains(&Key::Named(NamedKey::Shift));
        let alt_down = self.keys_pressed.contains(&Key::Named(NamedKey::Alt));

        let action = control_group_action(self.modern_camera_enabled(), ctrl_down, shift_down, alt_down);
        match action {
            ControlGroupAction::Assign => self.create_control_group(group_num, false),
            ControlGroupAction::Reinforce => self.create_control_group(group_num, true),
            ControlGroupAction::AddToSelection => self.add_control_group_to_selection(group_num),
            ControlGroupAction::View => self.view_control_group(group_num),
            ControlGroupAction::Select => self.select_control_group(group_num),
        }
    }

    /// C++ `SelectionXlat.cpp:1051` CREATE_TEAM keeps only `isLocallyControlled()`.
    /// C++ SelectionXlat.cpp:1051-1058 iterates the client drawable linked list
    /// in creation order — not selection order — so recall ordering, double-tap
    /// camera target, and command source scanning match across peers.
    /// `frame.objects` is sorted by ascending ObjectId, which is creation order.
    fn locally_controlled_selected_ids(&self) -> Option<Vec<ObjectId>> {
        let ids = self.ui_selected_ids(self.current_player_id);
        let frame = self.last_presentation_frame.as_ref()?;
        if self.modern_camera_enabled() {
            return modern_group_assignment(frame, &ids);
        }
        let selected: std::collections::HashSet<ObjectId> = ids.into_iter().collect();
        Some(frame
            .objects
            .iter()
            .filter(|object| selected.contains(&object.id) && frame.is_owned_by_local(object))
            .map(|object| object.id)
            .collect())
    }

    /// C++ `Player::processCreateTeamGameMessage` leftover `m_squads` / Squad xfer.
    pub(crate) fn record_control_group_create(&mut self, group_num: u8, ids: &[ObjectId]) {
        use crate::command_system::TeamSlotAction;

        if let Some(local_player) = self.game_logic.local_player_id() {
            self.game_logic.replay_pending.record_team_slot_owned(
                local_player as i32,
                group_num,
                TeamSlotAction::Create(ids),
            );
        }
    }

    /// Admit a control-group operation in the same user-input FIFO as selection
    /// and object orders. Its authoritative Player/squad mutation waits for the
    /// logic-frame command phase; the caller only mirrors drawables synchronously.
    fn admit_control_group_command(&mut self, command_type: crate::command_system::CommandType) {
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id: self.current_player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: Vec::new(),
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
    }

    /// C++ `getLiveObjects()` last member: `objlist[numObjs-1]->getDrawable()->getPosition()`.
    /// No `getControllingPlayer()==local` gate — ADD/SELECT double-tap and VIEW_TEAM
    /// center on the last live squad member even after hijack / snipe / capture.
    fn last_live_control_group_position(&self, stored: &[ObjectId]) -> Option<glam::Vec3> {
        let frame = self.last_presentation_frame.as_ref()?;
        let live = frame.filter_live_squad_ids(stored, false);
        let last = *live.last()?;
        frame.objects.by_id(last).map(|object| object.position)
    }

    fn focus_modern_group(&mut self, live: &[ObjectId]) {
        let Some(frame) = self.last_presentation_frame.as_ref() else { return };
        let points = live.iter()
            .filter_map(|&id| frame.objects.by_id(id))
            .map(|unit| unit.position)
            .collect();
        // Use the shorter visible half-extent at the current zoom.
        let view = &self.game_logic.session_view;
        let projection = view.camera.projection_matrix;
        let scale = projection.x_axis.x.abs().max(projection.y_axis.y.abs()).max(0.01);
        let radius = view.camera.camera_position.distance(view.target) / scale;
        if let Some(position) = modern_group_center(points, radius) {
            self.modern_focus_group(position);
        }
    }

    /// C++ `TheInGameUI->getFirstSelectedDrawable()` + `KINDOF_STRUCTURE`.
    fn first_selected_is_structure(&self) -> bool {
        self.last_presentation_frame.as_deref().is_some_and(|frame| {
            super::selection::selection_starts_with_structure(
                frame,
                &self.ui_selected_ids(self.current_player_id),
            )
        })
    }

    /// C++ `SelectionXlat.cpp:1079-1086` — `now = TheGameLogic->getFrame()`,
    /// double-tap when `now - m_lastGroupSelTime < 20` logic frames and the
    /// group matches. Logic frames, not wall-clock ms, so fast-forward,
    /// replay, and frame variance cannot diverge the window.
    fn note_control_group_double_tap(&mut self, group_num: u8) -> bool {
        const DOUBLE_TAP_FRAMES: u32 = 20;
        let now = self.game_logic.get_frame();
        let tap = matches!(
            self.last_control_group_select,
            Some((g, t)) if g == group_num && now.saturating_sub(t) < DOUBLE_TAP_FRAMES
        );
        self.last_control_group_select = Some((group_num, now));
        tap
    }

    /// C++ `MSG_META_CREATE_TEAM` + `Player::processCreateTeamGameMessage`.
    pub(super) fn create_control_group(&mut self, group_num: u8, reinforce: bool) {
        let Some(mut ids) = self.locally_controlled_selected_ids() else {
            self.host_push_info_message("Select your own units to assign a group.");
            return;
        };
        if reinforce {
            let Some(members) = self.game_logic.reinforced_hotkey_squad(
                self.current_player_id,
                group_num,
                &ids,
            ) else {
                return;
            };
            ids = members;
        }
        if self.modern_camera_enabled() {
            // Recall after editing a team starts a new double-tap sequence.
            self.last_control_group_select = None;
        }
        let count = ids.len();
        self.admit_control_group_command(crate::command_system::CommandType::CreateTeamSlot {
            slot: group_num,
            units: ids,
        });
        if count == 0 {
            info!("Cleared control group {}", group_num);
            return;
        }
        info!("Assigned {} units to control group {}", count, group_num);
    }

    /// C++ `MSG_META_ADD_TEAM` — add stored squad to selection; do not rewrite the squad.
    fn add_control_group_to_selection(&mut self, group_num: u8) {
        if self.modern_camera_enabled() {
            let Some(frame) = self.last_presentation_frame.as_deref() else { return };
            let Some(stored) = self.game_logic.pending_hotkey_squad(self.current_player_id, group_num)
            else { return };
            let current = self.ui_selected_ids(self.current_player_id);
            if let Some(selection) = super::selection::extend_local_selection(frame, current, stored) {
                // Legacy ADD_TEAM appends duplicate and captured members.
                // Record the actual edited roster so playback and the next
                // order see exactly the same units as the selection tray.
                self.host_set_selection_no_sound(self.current_player_id, selection);
                self.play_sound_effect(SoundType::Select);
            }
            // Shift+1 then 1 requests two different selections. Only treat
            // two plain presses of the same digit as a camera shortcut.
            self.last_control_group_select = None;
            return;
        }
        let double_tap = self.note_control_group_double_tap(group_num);
        if double_tap {
            let live = self
                .game_logic
                .live_player_hotkey_squad_ids(self.current_player_id, group_num)
                .unwrap_or_default();
            if let Some(pos) = self.last_live_control_group_position(&live) {
                let _ = self.host_center_camera_and_request_focus(pos);
            }
            return;
        }
        if self.first_selected_is_structure() {
            self.host_set_selection(self.current_player_id, Vec::new());
        }
        // C++ Player::processAddTeamGameMessage updates canonical Player
        // selection from GameLogic objects in the ordered logic command phase;
        // the presentation list below only mirrors drawable selection.
        self.admit_control_group_command(crate::command_system::CommandType::AddTeamSlot {
            slot: group_num,
        });
        let stored = self
            .game_logic
            .live_player_hotkey_squad_ids(self.current_player_id, group_num)
            .unwrap_or_default();
        let mut selection = self.ui_selected_ids(self.current_player_id);
        let live_ui = if let Some(frame) = self.last_presentation_frame.as_ref() {
            // C++ ADD_TEAM: all getLiveObjects(), no local-owner gate.
            let live = frame.filter_live_squad_ids(&stored, false);
            for id in live.iter().copied() {
                if !selection.contains(&id) {
                    selection.push(id);
                }
            }
            live
        } else {
            Vec::new()
        };
        // C++ MSG_ADD_TEAM0..9 — m_teamExists only, no pickAndPlay.
        self.host_mirror_owned_selection(self.current_player_id, selection);
        if !live_ui.is_empty() {
            self.play_sound_effect(SoundType::Select);
        }
    }

    /// C++ `MSG_META_VIEW_TEAM`: `if (group >= 1 && group <= 10) getHotkeySquad(group)`.
    /// Legacy VIEW_TEAM0 is a silent no-op; `getHotkeySquad(10)` is NULL.
    fn view_control_group(&mut self, group_num: u8) {
        if group_num > 9 || (group_num == 0 && !self.modern_camera_enabled()) {
            return;
        }
        if self.modern_camera_enabled() {
            self.last_control_group_select = None;
            if let Some(stored) = self.game_logic.pending_hotkey_squad(self.current_player_id, group_num)
                && let Some(frame) = self.last_presentation_frame.as_deref()
            {
                let live = super::selection::modern_group_members(frame, &stored);
                self.focus_modern_group(&live);
            }
            return;
        }
        let stored = self
            .game_logic
            .live_player_hotkey_squad_ids(self.current_player_id, group_num)
            .unwrap_or_default();
        if stored.is_empty() {
            info!("Control group {} is empty (view)", group_num);
            return;
        }
        if let Some(pos) = self.last_live_control_group_position(&stored) {
            let clamped = self.host_center_camera_and_request_focus(pos);
            info!("VIEW_TEAM residual camera jump to {:?}", clamped);
        }
    }

    /// C++ `MSG_META_SELECT_TEAM` + double-tap lookAt last live member.
    fn select_control_group(&mut self, group_num: u8) {
        let stored = self
            .game_logic
            .pending_hotkey_squad(self.current_player_id, group_num)
            .unwrap_or_default();
        let double_tap = self.note_control_group_double_tap(group_num);
        if self.modern_camera_enabled() {
            let Some(frame) = self.last_presentation_frame.as_deref() else { return };
            match modern_group_recall(frame, &stored, &self.selected_objects, double_tap) {
                GroupRecall::Unavailable => {
                    self.last_control_group_select = None;
                    self.host_push_info_message(&format!("Group {group_num} has no available units."));
                    return;
                }
                GroupRecall::Focus(ids) => {
                    self.focus_modern_group(&ids);
                    return;
                }
                GroupRecall::SelectMembers(ids) => {
                    self.host_set_selection_no_sound(self.current_player_id, ids);
                    self.play_sound_effect(SoundType::Select);
                    return;
                }
                GroupRecall::SelectTeam => {}
            }
        } else if double_tap {
            let live = self
                .game_logic
                .live_player_hotkey_squad_ids(self.current_player_id, group_num)
                .unwrap_or_default();
            if let Some(pos) = self.last_live_control_group_position(&live) {
                self.host_player_look_at(pos);
                info!(
                    "Control group {} double-tap camera jump to {:?}",
                    group_num, self.game_logic.session_view.target
                );
            }
            return;
        }

        // Keep the standard team command when the visible and stored
        // rosters match, including the player's control group statistics.
        self.admit_control_group_command(crate::command_system::CommandType::SelectTeamSlot {
            slot: group_num,
        });
        let selection = self
            .last_presentation_frame
            .as_ref()
            .map(|frame| frame.filter_live_squad_ids(&stored, true))
            .unwrap_or_default();
        self.host_mirror_owned_selection(self.current_player_id, selection);
        if !stored.is_empty() {
            self.play_sound_effect(SoundType::Select);
        }
        if stored.is_empty() {
            info!("Control group {} is empty", group_num);
        }
    }

    /// Live MetaEvent + default-hotkey path. `physical` supplies KEY_KP* /
    /// OEM punctuation VKs; `os_repeat` eats CommandMap autorepeat
    /// (C++ MetaEvent.cpp:463-470).
    pub(super) fn handle_mapped_key_press(
        &mut self,
        key: &Key,
        physical: Option<winit::keyboard::PhysicalKey>,
        os_repeat: bool,
    ) -> Result<(), String> {
        if !matches!(self.current_state, GameState::InGame | GameState::Paused) {
            if os_repeat {
                return Ok(());
            }
            match key {
                Key::Character(c) if c == "m" || c == "M" => {
                    self.toggle_background_music();
                }
                Key::Named(NamedKey::F11) => {
                    let current_fullscreen = self.window.fullscreen().is_some();
                    if let Err(e) = self.set_fullscreen(!current_fullscreen) {
                        error!("Failed to toggle fullscreen: {}", e);
                    } else {
                        info!("Toggled fullscreen mode: {}", !current_fullscreen);
                    }
                }
                Key::Named(NamedKey::Escape) => {
                    // C++ UseableIn SHELL: Escape is WindowXlat / menu
                    // navigation, never MSG_META_OPTIONS app-quit.
                    info!("Escape pressed in Menu/Loading — GUI navigation only");
                }
                _ => {}
            }
            let _ = self.try_dispatch_command_map_remap(key, physical.as_ref(), true, true)?;
            return Ok(());
        }

        let ctrl_down = self.keys_pressed.contains(&Key::Named(NamedKey::Control));

        // Retail chat: when open, keyboard goes to ChatPanel first.
        if matches!(self.current_state, GameState::InGame | GameState::Paused)
            && self.chat_panel.is_open()
        {
            if self.route_key_to_chat_panel(key) {
                return Ok(());
            }
        }

        // C++ MetaEvent eats KEY_STATE_AUTOREPEAT of known CommandMap keys
        // (no second meta). Chat already had its chance above.
        if os_repeat {
            return Ok(());
        }

        // A visible Diplomacy.wnd can decline focus. Give its Escape handler
        // the same precedence over OPTIONS that WindowXlat normally provides.
        #[cfg(feature = "game_client")]
        if matches!(key, Key::Named(NamedKey::Escape))
            && self.communicator_accepts_key()
            && self.game_client.diplomacy().is_active()
        {
            self.dismiss_communicator();
            return Ok(());
        }

        // C++ CommandXlat.cpp:2322-2326 — DISABLE_INPUT destroys gameplay
        // metas. OPTIONS and CLEAR_GAME_DATA remain session-control input, so
        // both the default Escape binding and a Keyboard Options remap must
        // still reach the quit/pause owner. While the pause itself owns the
        // disabled bit, Rust's host-only P pause binding is likewise treated
        // as session control for resume (never as a gameplay command).
        if !self.lookat_input_enabled() {
            let options_system_input = matches!(key, Key::Named(NamedKey::Escape))
                || self
                    .lookup_command_map_remap(key, physical.as_ref(), false, true)
                    .is_some_and(|name| disabled_input_command_map_is_system(&name));
            if options_system_input {
                self.apply_options_system_input()?;
                return Ok(());
            }

            let gameplay_key = fallback_gameplay_key(key, physical.as_ref());
            let resume_pause = self.game_paused
                && matches!(
                    &gameplay_key,
                    Key::Character(c)
                        if c.eq_ignore_ascii_case("p")
                            && !ctrl_down
                            && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                );
            if resume_pause {
                if matches!(self.current_state, GameState::Paused) {
                    self.request_state_change(GameState::InGame);
                } else {
                    self.toggle_pause()?;
                }
            }
            return Ok(());
        }

        // C++ MetaEventTranslator walks TheMetaMap so Keyboard Options remaps
        // apply on the next key. Number-row CREATE/SELECT/ADD/VIEW_TEAM stays
        // with FixSelectSquad.
        if self.try_dispatch_command_map_remap(key, physical.as_ref(), false, true)? {
            return Ok(());
        }

        // Retail CommandMap CAMERA_RESET KEY_KP5 residual. C++
        // MetaMap binds KEY_KP5/NONE -> MSG_META_CAMERA_RESET
        // (CommandXlat.cpp:3213 InGameUI::resetCamera). Numpad5 is
        // physical: NumLock gives Character("5"), else NamedKey::Clear.
        if !command_map_binds_host("CAMERA_RESET")
            && !ctrl_down
            && !self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
            && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
            && matches!(
                physical.as_ref(),
                Some(winit::keyboard::PhysicalKey::Code(
                    winit::keyboard::KeyCode::Numpad5
                ))
            )
        {
            self.reset_camera_view_hotkey();
            return Ok(());
        }

        // Chat and configured CommandMap bindings have already seen the
        // original key. C++'s remaining gameplay hotkeys still use the
        // DirectInput key position, not the character produced by the layout.
        let gameplay_key = fallback_gameplay_key(key, physical.as_ref());
        match &gameplay_key {
            Key::Named(NamedKey::Space) => {
                // Retail CommandMap VIEW_LAST_RADAR_EVENT KEY_SPACE.
                // Pause remains on P. C++ has no Alt+Space center binding.
                if !command_map_binds_host("VIEW_LAST_RADAR_EVENT") {
                    self.issue_named_command_from_ui("Command_ViewLastRadarEvent");
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("a")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Unit attitude Aggressive (Alt+A).
                self.issue_named_command_from_ui("Command_AttitudeAggressive");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("s")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Unit attitude Sleep / hold-fire (Alt+S).
                self.issue_named_command_from_ui("Command_AttitudeSleep");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("d")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Unit attitude Passive (Alt+D).
                self.issue_named_command_from_ui("Command_AttitudePassive");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("a")
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Control))
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // C++ MSG_META_TOGGLE_ATTACKMOVE flips InGameUI attack-move mode.
                if matches!(
                    self.pending_map_command,
                    Some(PendingMapCommand::AttackMove)
                ) || !self.ui_selected_ids(self.current_player_id).is_empty()
                {
                    self.toggle_attack_move_from_ui();
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("t")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select all attacking friendlies (Ctrl+Alt+T).
                self.select_all_friendly_attacking();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("t")
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Control))
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // C++ classic T-key ForceAttackGround residual at cursor.
                // Selection via presentation-first ui_selected_ids.
                let selected = self.ui_selected_ids(self.current_player_id);
                if selected.is_empty() {
                    // no-op
                } else {
                    if self.is_rmb_scrolling {
                        self.update_mouse_world_position();
                    }
                    let loc = self.mouse_world_position;
                    self.host_admit_user_command(
                        crate::command_system::GameCommand {
                            command_type: crate::command_system::CommandType::ForceAttackGround {
                                location: loc,
                            },
                            player_id: self.current_player_id,
                            command_id: 0,
                            timestamp: crate::platform::wall_time_now(),
                            selected_units: selected,
                            modifier_keys: crate::command_system::ModifierKeys {
                                ctrl: true,
                                shift: false,
                                alt: false,
                            },
                        },
                    );
                    // C++ CommandXlat MSG_DO_FORCE_ATTACK_GROUND is silent.
                }
            }
            Key::Named(NamedKey::Delete) => {
                let shift = self.keys_pressed.contains(&Key::Named(NamedKey::Shift));
                let cancelled = match delete_shortcut(ctrl_down, shift) {
                    None => return Ok(()),
                    Some(ProductionCancel::Head) => self.cancel_selected_production_queue_head(),
                    Some(ProductionCancel::All) => self.cancel_all_selected_production(),
                };
                // CommandXlat.cpp:3082-3090, DELETE_BEACON fallback.
                if !cancelled
                    && !command_map_binds_host("DELETE_BEACON")
                    && self.host_command_xlat_multiplayer_meta()
                {
                    self.issue_named_command_from_ui("Command_RemoveBeacon");
                }
            }
            Key::Named(NamedKey::Tab)
                if ctrl_down && self.keys_pressed.contains(&Key::Named(NamedKey::Shift)) =>
            {
                // Cycle control groups (Ctrl+Shift+Tab).
                let backwards = self.keys_pressed.contains(&Key::Named(NamedKey::Alt));
                self.cycle_control_group_selection(backwards);
            }
            Key::Named(NamedKey::Tab) if !ctrl_down => {
                // Retail CommandMap DIPLOMACY KEY_TAB.
                if !command_map_binds_host("DIPLOMACY") {
                    self.toggle_diplomacy_panel_hotkey();
                }
            }
            Key::Named(NamedKey::F1) => self.handle_camera_view_hotkey(0),
            Key::Named(NamedKey::F2) => self.handle_camera_view_hotkey(1),
            Key::Named(NamedKey::F3) => self.handle_camera_view_hotkey(2),
            Key::Named(NamedKey::F4) => self.handle_camera_view_hotkey(3),
            Key::Named(NamedKey::F5) => self.handle_camera_view_hotkey(4),
            Key::Named(NamedKey::F6) => self.handle_camera_view_hotkey(5),
            Key::Named(NamedKey::F7) => self.handle_camera_view_hotkey(6),
            Key::Named(NamedKey::F8) => self.handle_camera_view_hotkey(7),
            Key::Character(c)
                if (c == "m" || c == "M")
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                self.toggle_background_music();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("v")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && cfg!(any(feature = "dev-tools", feature = "internal")) =>
            {
                // A paste chord must never finish an ordinary match.
                self.debug_show_victory(Some(self.current_player_id));
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("v")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Cycle ready special-power structures (Ctrl+Alt+V).
                self.cycle_ready_special_power_structure(1);
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("v")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Fire ready superweapon / special power (map click).
                self.issue_named_command_from_ui("Command_DoSpecialPower");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("l")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && cfg!(any(feature = "dev-tools", feature = "internal")) =>
            {
                // Debug residual only — not retail CommandMap.
                let winner = self.host_first_opponent_id(self.current_player_id);
                self.debug_show_victory(winner);
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("p")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Cycle busy producers (Ctrl+Alt+P).
                self.cycle_busy_producer_selection(1);
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("p")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Toggle pause with 'P' key
                self.toggle_pause()?;
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("s")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // C++ MSG_META_STOP: stop selected units immediately.
                if !command_map_binds_host("STOP") {
                    self.issue_named_command_from_ui("Command_Stop");
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("d")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // C&C Generals standard Deploy (CommandMap DEPLOY commented but UI uses D).
                self.issue_named_command_from_ui("Command_Deploy");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("u")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select garrisoned structures (Ctrl+Alt+U).
                self.select_all_garrisoned_structures();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("u")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Harvester return supplies (Alt+U).
                self.issue_named_command_from_ui("Command_ReturnSupplies");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("u")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Evacuate / unload transport or garrison.
                self.issue_named_command_from_ui("Command_Evacuate");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("n")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Shift)) =>
            {
                // Colonel Burton remote charge detonate.
                self.issue_named_command_from_ui("Command_DetonateRemoteDemoCharges");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("r")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select all repairing units (Ctrl+Alt+R).
                self.select_all_repairing_units();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("r")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Aircraft return-to-base (Alt+R).
                self.issue_named_command_from_ui("Command_ReturnToBase");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("r")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Dozer/Worker repair: arm structure click.
                self.issue_named_command_from_ui("Command_Repair");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("y")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select all patrolling (Ctrl+Alt+Y).
                self.select_all_friendly_patrolling();
            }
            Key::Character(c) if c.eq_ignore_ascii_case("y") && !ctrl_down => {
                // Set factory rally point.
                self.issue_named_command_from_ui("Command_SetRallyPoint");
            }
            Key::Character(c) if c.eq_ignore_ascii_case("o") && !ctrl_down => {
                // China nuclear plant overcharge.
                self.issue_named_command_from_ui("Command_ToggleOvercharge");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("c")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Chinook combat drop (Alt+C).
                self.issue_named_command_from_ui("Command_CombatDrop");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("c")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Infantry capture-building: arm structure click.
                self.issue_named_command_from_ui("Command_CaptureBuilding");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("g")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select all guarding friendlies (Ctrl+Alt+G).
                self.select_all_friendly_guarding();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("g")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // C++ CommandMap Alt+G / ButtonGeneral: togglePurchaseScience only.
                self.try_purchase_next_generals_science();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("g")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // C++ Guard: arm map-click Guard (location or unit).
                self.issue_named_command_from_ui("Command_Guard");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("x")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Dozer/Worker clear nearest mine (Alt+X).
                self.issue_named_command_from_ui("Command_ClearMines");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("x")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Retail CommandMap SCATTER KEY_X.
                if !command_map_binds_host("SCATTER") {
                    self.issue_named_command_from_ui("Command_Scatter");
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("z")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Clear path waypoints (Alt+Z).
                self.clear_selected_path_waypoints();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("z")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Sticky waypoint mode (Alt still force-on while held).
                self.sticky_waypoint_mode = !self.sticky_waypoint_mode;
                // C++ CommandXlat MSG_META_BEGIN/END_WAYPOINTS is hold-Alt, silent.
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("q")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select all combat units (Ctrl+Alt+Q).
                self.select_all_friendly_combat();
            }
            Key::Character(c) if c.eq_ignore_ascii_case("q") && !ctrl_down => {
                // Retail CommandMap SELECT_ALL KEY_Q.
                if !command_map_binds_host("SELECT_ALL") {
                    self.select_all_friendly_units();
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("e")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select veteran+ units (Ctrl+Alt+E).
                self.select_all_friendly_veterans();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("e")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Resume unfinished construction (Alt+E).
                self.resume_selected_construction();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("e")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Retail CommandMap SELECT_MATCHING_UNITS KEY_E.
                if !command_map_binds_host("SELECT_MATCHING_UNITS") {
                    self.select_matching_units_hotkey();
                }
            }
            Key::Character(c)
                if (c == "[" || c == "{")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Shrink guard radius (Alt+[).
                self.adjust_selected_guard_radius(-15.0);
            }
            Key::Character(c)
                if (c == "]" || c == "}")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Grow guard radius (Alt+]).
                self.adjust_selected_guard_radius(15.0);
            }
            Key::Character(c)
                if (c == "[" || c == "{")
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Construction tab previous.
                self.cycle_construction_tab(-1);
            }
            Key::Character(c)
                if (c == "]" || c == "}")
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Construction tab next.
                self.cycle_construction_tab(1);
            }
            Key::Character(c)
                if (c == "." || c == ">")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Shift)) =>
            {
                // Stop all friendly mobile units (Ctrl+Shift+.).
                self.stop_all_friendly_units();
            }
            Key::Character(c)
                if (c == "." || c == ">")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Cycle idle military (Ctrl+Alt+.).
                self.cycle_idle_military_selection(1);
            }
            Key::Character(c)
                if (c == "," || c == "<")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Cycle idle military (Ctrl+Alt+,).
                self.cycle_idle_military_selection(-1);
            }
            Key::Character(c) if (c == "." || c == ">") && !ctrl_down => {
                // Retail SELECT_IDLE_WORKER (period key).
                self.host_select_next_idle_worker_from_control_bar();
            }
            Key::Character(c) if c == "," || c == "<" => {
                // Modern comma reverses the cycle. Retail uses the same next-worker list.
                self.host_cycle_idle_worker(true);
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("w")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select docked aircraft (Ctrl+Alt+W).
                self.select_all_docked_aircraft();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("w")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Cycle primary/secondary weapon (Alt+W).
                self.issue_named_command_from_ui("Command_SwitchWeapons");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("i")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // China Hacker HackInternet (Alt+I).
                self.issue_named_command_from_ui("Command_HackInternet");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("m")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select all moving friendlies (Ctrl+Alt+M).
                self.select_all_friendly_moving();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("m")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Ambulance CleanupArea (Alt+M).
                self.issue_named_command_from_ui("Command_CleanupArea");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("w")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Retail CommandMap SELECT_ALL_AIRCRAFT KEY_W.
                if !command_map_binds_host("SELECT_ALL_AIRCRAFT") {
                    self.select_all_friendly_aircraft();
                }
            }
            Key::Character(c) if c.eq_ignore_ascii_case("h") && !ctrl_down => {
                // Retail CommandMap VIEW_COMMAND_CENTER KEY_H.
                if !command_map_binds_host("VIEW_COMMAND_CENTER") {
                    self.issue_named_command_from_ui("Command_ViewCommandCenter");
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("h")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select gathering units (Ctrl+Alt+H).
                self.select_all_friendly_gathering();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("h")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Toggle health bars (Alt+H).
                self.toggle_health_bars_hotkey();
            }
            Key::Character(c) if c.eq_ignore_ascii_case("h") && ctrl_down => {
                // Retail CommandMap SELECT_HERO Ctrl+H.
                if !command_map_binds_host("SELECT_HERO") {
                    self.select_hero_units_hotkey();
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("i")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select idle harvesters (Ctrl+Alt+I).
                self.select_idle_harvesters();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("k")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select stealthed friendlies (Ctrl+Alt+K).
                self.select_all_friendly_stealthed();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("j")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select occupied transports (Ctrl+Alt+J).
                self.select_all_occupied_transports();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("i")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Shift)) =>
            {
                // Select all harvesters / supply collectors.
                self.select_all_harvesters();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("i")
                    && ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Shift)) =>
            {
                // Select all idle military (Ctrl+I).
                self.select_all_idle_military();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("f")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Camera follow primary selection (Alt+F).
                self.toggle_camera_follow_selection();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("f")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Control)) =>
            {
                // Retail CommandMap CREATE_FORMATION Ctrl+F.
                if !command_map_binds_host("CREATE_FORMATION") {
                    self.issue_named_command_from_ui("Command_CreateFormation");
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("b")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select constructing workers (Ctrl+Alt+B).
                self.select_all_constructing_workers();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("b")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                    && !ctrl_down =>
            {
                // Demo tertiary suicide (Alt+B).
                self.issue_named_command_from_ui("Command_DemoTertiarySuicide");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("b")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Control)) =>
            {
                // Retail CommandMap PLACE_BEACON Ctrl+B.
                // C++ CommandXlat.cpp:3063-3080 arms the beacon GUI command
                // only in non-replay multiplayer games.
                if !command_map_binds_host("PLACE_BEACON")
                    && self.host_command_xlat_multiplayer_meta()
                {
                    self.issue_named_command_from_ui("Command_PlaceBeacon");
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("c")
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Control)) =>
            {
                // Retail CommandMap ALL_CHEER Ctrl+C.
                // C++ CommandXlat.cpp:3469-3477 cheers only in multiplayer.
                if !command_map_binds_host("ALL_CHEER") && self.host_is_in_multiplayer_game() {
                    self.issue_named_command_from_ui("Command_Cheer");
                }
            }
            Key::Named(NamedKey::ArrowRight)
                if ctrl_down && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Damaged structure cycle (Ctrl+Alt+Right).
                self.cycle_damaged_structure_selection(1);
            }
            Key::Named(NamedKey::ArrowLeft)
                if ctrl_down && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Damaged structure cycle (Ctrl+Alt+Left).
                self.cycle_damaged_structure_selection(-1);
            }
            Key::Named(NamedKey::ArrowRight) if ctrl_down => {
                // Retail SELECT_NEXT_UNIT Ctrl+Right.
                self.cycle_friendly_selection(1);
            }
            Key::Named(NamedKey::ArrowLeft) if ctrl_down => {
                // Retail SELECT_PREV_UNIT Ctrl+Left.
                self.cycle_friendly_selection(-1);
            }
            Key::Named(NamedKey::ArrowUp)
                if ctrl_down && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Damaged unit cycle (Ctrl+Alt+Up).
                self.cycle_damaged_unit_selection(1);
            }
            Key::Named(NamedKey::ArrowDown)
                if ctrl_down && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Damaged unit cycle (Ctrl+Alt+Down).
                self.cycle_damaged_unit_selection(-1);
            }
            Key::Named(NamedKey::ArrowUp) if ctrl_down => {
                // Retail SELECT_NEXT_WORKER Ctrl+Up.
                self.cycle_friendly_worker_selection(1);
            }
            Key::Named(NamedKey::ArrowDown) if ctrl_down => {
                // Retail SELECT_PREV_WORKER Ctrl+Down.
                self.cycle_friendly_worker_selection(-1);
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("a")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select all friendlies near camera (Ctrl+Alt+A).
                self.select_all_friendly_on_screen();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("a")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Shift)) =>
            {
                // Sticky auto-attack (Ctrl+Shift+A): RMB move becomes attack-move.
                // Stored on engine; MouseCommandContext path honors via force AttackMove.
                self.sticky_auto_attack = !self.sticky_auto_attack;
                // C++ has no Auto-attack HUD overlay; leftover is silent.
            }
            Key::Named(NamedKey::F9) => {
                // Retail CommandMap TOGGLE_CONTROL_BAR KEY_F9.
                // C++ CommandXlat.cpp:3144 F9 -> MSG_META_TOGGLE_CONTROL_BAR
                // -> WND ToggleControlBar; :3156-3170 no-op in playback.
                if !command_map_binds_host("TOGGLE_CONTROL_BAR")
                    && !self.presentation_or_boot_in_replay_game()
                {
                    #[cfg(feature = "game_client")]
                    {
                        self.toggle_owned_control_bar(true);
                    }
                    self.game_hud_mut().toggle_visibility();
                    info!(
                        "Control bar visibility toggled (visible={})",
                        self.game_hud().hud_visible()
                    );
                }
            }

            Key::Character(c)
                if c.eq_ignore_ascii_case("s")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Select all friendly structures (Ctrl+Alt+S).
                self.select_all_friendly_structures();
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("s")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Shift)) =>
            {
                // Sell selected structures (Ctrl+Shift+S).
                self.issue_named_command_from_ui("Command_Sell");
            }
            Key::Character(c) if c.eq_ignore_ascii_case("s") && ctrl_down => {
                self.quick_save_from_hotkey("Ctrl+S");
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("l")
                    && ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                self.quick_load_from_hotkey("Ctrl+L");
            }
            Key::Named(NamedKey::Enter) => {
                // Retail CommandMap CHAT_EVERYONE KEY_ENTER.
                if !command_map_binds_host("CHAT_EVERYONE")
                    && self.host_command_xlat_multiplayer_meta()
                {
                    self.open_chat_hotkey(crate::ui::ChatTarget::All);
                }
            }
            Key::Named(NamedKey::Backspace) => {
                if ctrl_down && self.keys_pressed.contains(&Key::Named(NamedKey::Shift)) {
                    // Retail DEMO_INSTANT_QUIT Shift+Ctrl+Backspace.
                    info!("DEMO_INSTANT_QUIT residual — exiting");
                    self.request_state_change(GameState::Exiting);
                } else if !command_map_binds_host("CHAT_ALLIES")
                    && self.host_command_xlat_multiplayer_meta()
                {
                    self.open_chat_hotkey(crate::ui::ChatTarget::Allies);
                }
            }
            Key::Named(NamedKey::F12) => {
                // Retail CommandMap TAKE_SCREENSHOT KEY_F12.
                if !command_map_binds_host("TAKE_SCREENSHOT") {
                    self.take_screenshot_hotkey();
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("t")
                    && ctrl_down
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
                    && self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Retail TOGGLE_CAMERA_TRACKING_DRAWABLE Shift+Alt+Ctrl+T.
                if !command_map_binds_host("TOGGLE_CAMERA_TRACKING_DRAWABLE") {
                    self.toggle_camera_tracking_drawable_hotkey();
                }
            }
            Key::Character(c)
                if c.eq_ignore_ascii_case("f")
                    && !ctrl_down
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
                    && !self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) =>
            {
                // Retail TOGGLE_FAST_FORWARD_REPLAY KEY_F.
                if !command_map_binds_host("TOGGLE_FAST_FORWARD_REPLAY") {
                    self.toggle_replay_fast_forward_hotkey();
                }
            }
            Key::Named(NamedKey::Escape) => {
                // C++ MSG_META_OPTIONS always ToggleQuitMenu (CommandXlat.cpp:3091).
                // Placement/pending commands cancel via RMB, not OPTIONS.
                match self.current_state {
                    GameState::InGame => {
                        if self.chat_panel.is_open() {
                            self.chat_panel.close();
                            info!("Escape closed chat residual");
                        } else if self.diplomacy_panel.is_active() {
                            self.diplomacy_panel.close();
                            info!("Escape closed diplomacy panel residual");
                        } else {
                            // Retail CommandMap `OPTIONS` routes Escape to
                            // MSG_META_OPTIONS -> ToggleQuitMenu().
                            self.apply_meta_options_interrupt();
                            #[cfg(feature = "game_client")]
                            if self.host_toggle_retail_quit_menu()? {
                                info!("Escape opened/toggled the retail QuitMenu WND");
                            } else {
                                info!("Escape QuitMenu WND unavailable - using pause fallback");
                                self.request_state_change(GameState::Paused);
                            }
                            #[cfg(not(feature = "game_client"))]
                            {
                                info!("Escape pressed in InGame state - pausing");
                                self.request_state_change(GameState::Paused);
                            }
                        }
                    }
                    GameState::Paused => {
                        self.apply_meta_options_interrupt();
                        info!("Escape pressed in Paused state - resuming");
                        self.request_state_change(GameState::InGame);
                    }
                    GameState::Menu | GameState::Loading => {
                        // C++ shell Escape is WindowXlat / menu callbacks, never app-quit.
                    }
                    GameState::Victory | GameState::Defeat => {
                        info!("Escape pressed in endgame - returning to menu");
                        self.request_state_change(GameState::Menu);
                    }
                    GameState::Exiting | GameState::Initializing => {}
                }
            }
            Key::Named(NamedKey::F11) => {
                // Toggle fullscreen mode
                let current_fullscreen = self.window.fullscreen().is_some();
                if let Err(e) = self.set_fullscreen(!current_fullscreen) {
                    error!("Failed to toggle fullscreen: {}", e);
                } else {
                    info!("Toggled fullscreen mode: {}", !current_fullscreen);
                }
            }
            _ => {}
        }

        Ok(())
    }

    /// Retail SAVE_VIEW / VIEW_VIEW (Ctrl+Fn save, Fn recall) residual.
    pub(super) fn handle_camera_view_hotkey(&mut self, slot: usize) {
        // C++ LookAtXlat.cpp:550-587 SAVE_VIEW / VIEW_VIEW stores full ViewLocation.
        self.save_or_recall_camera_view(slot);
    }

    /// Retail CHAT_EVERYONE / CHAT_ALLIES.
    pub(super) fn open_chat_hotkey(&mut self, target: crate::ui::ChatTarget) {
        let name = if let Some(frame) = self.last_presentation_frame.as_ref() {
            frame
                .players
                .iter()
                .find(|p| p.id == self.current_player_id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("Player{}", self.current_player_id))
        } else {
            self.ui_player_name(self.current_player_id)
                .unwrap_or_else(|| format!("Player{}", self.current_player_id))
        };
        self.chat_panel.set_local_player_name(&name);
        self.chat_panel.set_target(target);
        let _ = self.chat_panel.open();
    }

    pub(super) fn route_key_to_chat_panel(&mut self, key: &Key) -> bool {
        use crate::ui::KeyCode;
        // Prefer UI key mapping then character text insert.
        if let Some(ui_key) = Self::to_ui_key_code(key) {
            if self.chat_panel.press_key(ui_key) {
                // Drain sent messages into HUD log.
                for ev in self.chat_panel.drain_events() {
                    if let crate::ui::ChatEvent::MessageSent { text, target } = ev {
                        let prefix = match target {
                            crate::ui::ChatTarget::All => "[All]",
                            crate::ui::ChatTarget::Allies => "[Allies]",
                            crate::ui::ChatTarget::Player(_) => "[Whisper]",
                        };
                        let msg = format!("{prefix} {text}");
                        self.host_push_info_message(&msg);
                        if let Some(session) = self.live_multiplayer.as_ref() {
                            let mask = match target {
                                crate::ui::ChatTarget::All => 0xFF,
                                crate::ui::ChatTarget::Allies => {
                                    let local_id = self.local_player_id_for_ui();
                                    let local_team = self
                                        .game_logic
                                        .get_player(local_id)
                                        .map(|p| p.team);
                                    let mut allied_mask = 0u8;
                                    for pid in 0u32..8 {
                                        if let Some(p) = self.game_logic.get_player(pid) {
                                            if Some(p.team) == local_team {
                                                allied_mask |= 1u8 << (pid as u8);
                                            }
                                        }
                                    }
                                    if allied_mask == 0 { 0xFF } else { allied_mask }
                                }
                                crate::ui::ChatTarget::Player(pid) => {
                                    if pid < 8 { 1u8 << (pid as u8) } else { 0xFF }
                                }
                            };
                            if let Err(err) = session.send_chat(text, mask) {
                                warn!("Failed to send live multiplayer chat: {err}");
                            }
                        }
                    }
                }
                return true;
            }
        }
        if let Key::Character(s) = key {
            if self.chat_panel.type_text(s) {
                return true;
            }
        }
        false
    }

    /// Retail TOGGLE_CAMERA_TRACKING_DRAWABLE.
    /// C++ CommandXlat.cpp:3216-3218 only enables; off is auto-clear on empty
    /// selection (GameClient.cpp:587-597).
    pub(super) fn toggle_camera_tracking_drawable_hotkey(&mut self) {
        self.camera_tracking_selection = true;
        info!("Camera tracking selection enabled");
    }

    /// Retail TOGGLE_FAST_FORWARD_REPLAY (m_TiVOFastMode).
    /// C++ MetaEvent.cpp:473-489 — replay-only unless debug cheats; GUI:FF_ON/OFF.
    pub(super) fn toggle_replay_fast_forward_hotkey(&mut self) {
        if !self.presentation_or_boot_in_replay_game() {
            return;
        }
        self.replay_fast_forward = !self.replay_fast_forward;
        let key = if self.replay_fast_forward {
            "GUI:FF_ON"
        } else {
            "GUI:FF_OFF"
        };
        // C++ TheInGameUI->message(TheGameText->fetch(key)): the receiving
        // client's text, "MISSING: '...'" included.
        let msg = self.receiving_game_text(key).0;
        self.host_push_info_message(&msg);
        info!("{msg}");
    }

    /// C++ CommandXlat.cpp:3098–3140 and :3924–3941.
    #[cfg(feature = "game_client")]
    fn apply_graphics_meta_hotkey(
        &mut self,
        action: game_engine::common::message_stream::GraphicsMetaAction,
    ) {
        let logic = self.game_logic.host_mut();
        let Some(key) = game_client::message_stream::meta_event::apply_receiving_graphics_meta(
            action,
            logic.world_services.common(),
            &mut logic.show_behind_building_markers,
        ) else {
            return;
        };
        let message = self.receiving_game_text(key).0;
        self.host_push_info_message(&message);
    }

    /// Look up the receiving CommandMap chord without dispatching it. Number
    /// row team commands stay with the physical-number control-group path.
    pub(super) fn lookup_command_map_remap(
        &self,
        key: &Key,
        physical: Option<&winit::keyboard::PhysicalKey>,
        shell: bool,
        key_down: bool,
    ) -> Option<String> {
        #[cfg(feature = "game_client")]
        {
            let code = os_key_to_command_map_vk(key, physical)?;
            if (0x30..=0x39).contains(&code) {
                return None;
            }
            let mut mods = 0u32;
            if self.keys_pressed.contains(&Key::Named(NamedKey::Control)) {
                mods |= 1;
            }
            if self.keys_pressed.contains(&Key::Named(NamedKey::Alt)) {
                mods |= 2;
            }
            if self.keys_pressed.contains(&Key::Named(NamedKey::Shift)) {
                mods |= 4;
            }
            let usable = if shell {
                game_client::message_stream::meta_event::COMMAND_MAP_USABLE_SHELL
            } else {
                game_client::message_stream::meta_event::COMMAND_MAP_USABLE_GAME
            };
            game_client::message_stream::meta_event::lookup_receiving_command_map(
                self.game_client.meta_map(),
                code,
                mods,
                usable,
                key_down,
            )
        }
        #[cfg(not(feature = "game_client"))]
        {
            let _ = (key, physical, shell, key_down);
            None
        }
    }

    /// MSG_META_OPTIONS is the one user-visible meta CommandXlat keeps while
    /// input is disabled. Prefer the retail QuitMenu owner; use the legacy
    /// pause state only when that WND owner is unavailable.
    fn apply_options_system_input(&mut self) -> Result<bool, String> {
        self.apply_meta_options_interrupt();
        #[cfg(feature = "game_client")]
        if self.host_toggle_retail_quit_menu()? {
            return Ok(true);
        }
        if matches!(self.current_state, GameState::Paused) {
            self.request_state_change(GameState::InGame);
            return Ok(true);
        }
        if self.game_paused {
            // The host-only P pause can pause without entering GameState::Paused.
            // OPTIONS still owns resume in that legacy projection.
            self.host_set_paused(false);
            self.ui_manager
                .queue_event(UIEvent::ChangeScreen(Screen::GameHUD));
            return Ok(true);
        }
        if matches!(self.current_state, GameState::InGame) {
            self.request_state_change(GameState::Paused);
            return Ok(true);
        }
        Ok(false)
    }

    /// Consult Keyboard Options / CommandMap.ini remaps. Returns true when the
    /// chord was consumed as a remapped meta command.
    pub(super) fn try_dispatch_command_map_remap(
        &mut self,
        key: &Key,
        physical: Option<&winit::keyboard::PhysicalKey>,
        shell: bool,
        key_down: bool,
    ) -> Result<bool, String> {
        #[cfg(feature = "game_client")]
        {
            let Some(name) = self.lookup_command_map_remap(key, physical, shell, key_down)
            else {
                return Ok(false);
            };
            let upper = name.to_ascii_uppercase();
            if upper.contains("CREATE_TEAM")
                || upper.contains("SELECT_TEAM")
                || upper.contains("ADD_TEAM")
                || upper.contains("VIEW_TEAM")
            {
                return Ok(false);
            }
            // C++ MetaEvent.cpp:56-71 SAVE_VIEW1..8 / VIEW_VIEW1..8.
            if let Some(slot) = command_map_view_slot("SAVE_VIEW", &upper) {
                self.store_or_apply_camera_view(slot, true);
                return Ok(true);
            }
            if let Some(slot) = command_map_view_slot("VIEW_VIEW", &upper) {
                self.store_or_apply_camera_view(slot, false);
                return Ok(true);
            }

            Ok(match upper.as_str() {
                "DEMO_GIVE_RANKLEVEL" | "DEMO_TAKE_RANKLEVEL"
                | "DEMO_GIVE_SCIENCEPURCHASEPOINTS" | "DEMO_GIVE_ALL_SCIENCES"
                | "CHEAT_GIVE_SCIENCEPURCHASEPOINTS" | "CHEAT_GIVE_ALL_SCIENCES" => {
                    use game_engine::common::message_stream::ReceivingRankScienceAction as Action;
                    if upper.starts_with("CHEAT_") && self.game_logic.isInNetworkGame() {
                        false
                    } else {
                        let action = match upper.as_str() {
                            "DEMO_GIVE_RANKLEVEL" => Action::GiveRank,
                            "DEMO_TAKE_RANKLEVEL" => Action::TakeRank,
                            "DEMO_GIVE_SCIENCEPURCHASEPOINTS" | "CHEAT_GIVE_SCIENCEPURCHASEPOINTS" => Action::AddPurchasePoint,
                            _ => Action::GrantAllSciences,
                        };
                        self.apply_receiving_rank_science_action(action)?;
                        true
                    }
                }
                "TOGGLE_FAST_FORWARD_REPLAY" => {
                    self.toggle_replay_fast_forward_hotkey();
                    true
                }
                "TOGGLE_LOWER_DETAILS" => {
                    self.apply_graphics_meta_hotkey(
                        game_engine::common::message_stream::GraphicsMetaAction::ToggleLowerDetails,
                    );
                    true
                }
                #[cfg(any(debug_assertions, feature = "internal"))]
                "DEMO_TOGGLE_BEHIND_BUILDINGS" => {
                    self.apply_graphics_meta_hotkey(
                        game_engine::common::message_stream::GraphicsMetaAction::ToggleBehindBuildings,
                    );
                    true
                }
                "SELECT_ALL" => {
                    self.select_all_friendly_units();
                    true
                }
                "SELECT_ALL_AIRCRAFT" => {
                    self.select_all_friendly_aircraft();
                    true
                }
                "SELECT_MATCHING_UNITS" => {
                    self.select_matching_units_hotkey();
                    true
                }
                "SELECT_HERO" => {
                    self.select_hero_units_hotkey();
                    true
                }
                "SELECT_NEXT_UNIT" => {
                    self.cycle_friendly_selection(1);
                    true
                }
                "SELECT_PREV_UNIT" => {
                    self.cycle_friendly_selection(-1);
                    true
                }
                "SELECT_NEXT_WORKER" => {
                    self.cycle_friendly_worker_selection(1);
                    true
                }
                "SELECT_PREV_WORKER" => {
                    self.cycle_friendly_worker_selection(-1);
                    true
                }
                "SCATTER" => {
                    self.issue_named_command_from_ui("Command_Scatter");
                    true
                }
                "STOP" => {
                    self.issue_named_command_from_ui("Command_Stop");
                    true
                }
                "DEPLOY" => {
                    self.issue_named_command_from_ui("Command_Deploy");
                    true
                }
                "PLACE_BEACON" => {
                    self.issue_named_command_from_ui("Command_PlaceBeacon");
                    true
                }
                "DELETE_BEACON" => {
                    self.issue_named_command_from_ui("Command_RemoveBeacon");
                    true
                }
                "VIEW_LAST_RADAR_EVENT" => {
                    self.issue_named_command_from_ui("Command_ViewLastRadarEvent");
                    true
                }
                "VIEW_COMMAND_CENTER" => {
                    self.issue_named_command_from_ui("Command_ViewCommandCenter");
                    true
                }
                "CHEER" | "ALL_CHEER" => {
                    self.issue_named_command_from_ui("Command_Cheer");
                    true
                }
                "CREATE_FORMATION" => {
                    self.issue_named_command_from_ui("Command_CreateFormation");
                    true
                }
                "DIPLOMACY" => {
                    self.toggle_diplomacy_panel_hotkey();
                    true
                }
                "TOGGLE_CONTROL_BAR" => {
                    if self.presentation_or_boot_in_replay_game() {
                        return Ok(true);
                    }
                    #[cfg(feature = "game_client")]
                    {
                        self.toggle_owned_control_bar(true);
                    }
                    self.game_hud_mut().toggle_visibility();
                    true
                }
                "TAKE_SCREENSHOT" => {
                    self.take_screenshot_hotkey();
                    true
                }
                "CHAT_EVERYONE" => {
                    if self.host_command_xlat_multiplayer_meta() {
                        self.open_chat_hotkey(crate::ui::ChatTarget::All);
                    }
                    true
                }
                "CHAT_ALLIES" => {
                    if self.host_command_xlat_multiplayer_meta() {
                        self.open_chat_hotkey(crate::ui::ChatTarget::Allies);
                    }
                    true
                }
                "TOGGLE_CAMERA_TRACKING_DRAWABLE" => {
                    self.toggle_camera_tracking_drawable_hotkey();
                    true
                }
                "DEMO_TOGGLE_ZOOM_LOCK" => {
                    // CommandXlat.cpp4867: toggle the driving View, not a
                    // process-global TacticalView selected by another session.
                    let limited = self
                        .game_logic
                        .session_view
                        .camera
                        .native_camera
                        .toggle_zoom_limited();
                    self.host_push_info_message(if limited {
                        "Camera Zoom Limit: ON"
                    } else {
                        "Camera Zoom Limit: OFF"
                    });
                    true
                }
                "CAMERA_RESET" => {
                    self.reset_camera_view_hotkey();
                    true
                }
                // C++ MetaEvent.cpp CommandMap BEGIN/END camera + force metas.
                "BEGIN_CAMERA_ROTATE_LEFT" => {
                    self.camera_rotate_left_held = true;
                    true
                }
                "END_CAMERA_ROTATE_LEFT" => {
                    self.camera_rotate_left_held = false;
                    true
                }
                "BEGIN_CAMERA_ROTATE_RIGHT" => {
                    self.camera_rotate_right_held = true;
                    true
                }
                "END_CAMERA_ROTATE_RIGHT" => {
                    self.camera_rotate_right_held = false;
                    true
                }
                "BEGIN_CAMERA_ZOOM_IN" => {
                    self.camera_zoom_in_held = true;
                    true
                }
                "END_CAMERA_ZOOM_IN" => {
                    self.camera_zoom_in_held = false;
                    true
                }
                "BEGIN_CAMERA_ZOOM_OUT" => {
                    self.camera_zoom_out_held = true;
                    true
                }
                "END_CAMERA_ZOOM_OUT" => {
                    self.camera_zoom_out_held = false;
                    true
                }
                "BEGIN_FORCEATTACK" => {
                    self.meta_force_attack_held = true;
                    true
                }
                "END_FORCEATTACK" => {
                    self.meta_force_attack_held = false;
                    true
                }
                "BEGIN_FORCEMOVE" => {
                    self.meta_force_move_held = true;
                    true
                }
                "END_FORCEMOVE" => {
                    self.meta_force_move_held = false;
                    true
                }
                "FOLLOW" => {
                    self.toggle_camera_tracking_drawable_hotkey();
                    true
                }
                "CHAT_PLAYERS" => {
                    if self.host_command_xlat_multiplayer_meta() {
                        self.open_chat_hotkey(crate::ui::ChatTarget::All);
                    }
                    true
                }
                "OPTIONS" => {
                    // C++ CommandXlat.cpp:3091-3094 MSG_META_OPTIONS → ToggleQuitMenu.
                    #[cfg(feature = "game_client")]
                    if !self.host_toggle_retail_quit_menu()?
                        && matches!(self.current_state, GameState::InGame)
                    {
                        info!("OPTIONS QuitMenu WND unavailable - using pause fallback");
                        self.request_state_change(GameState::Paused);
                    }
                    #[cfg(not(feature = "game_client"))]
                    if matches!(self.current_state, GameState::InGame) {
                        self.request_state_change(GameState::Paused);
                    }
                    true
                }
                _ => false,
            })
        }
        #[cfg(not(feature = "game_client"))]
        {
            let _ = (key, physical, shell, key_down);
            Ok(false)
        }
    }

    /// Follow the first selected drawable (C++ GameClient.cpp:587-597).
    pub(super) fn update_camera_tracking_drawable(&mut self) {
        if !self.camera_tracking_selection {
            return;
        }
        // Selection via presentation-first ui_selected_ids.
        // C++ `getFirstSelectedDrawable()` is the first list entry, not centroid.
        let ids = self.ui_selected_ids(self.current_player_id);
        let Some(first) = ids.first().copied() else {
            self.camera_tracking_selection = false;
            return;
        };
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let Some(obj) = frame.objects.by_id(first) else {
            return;
        };
        let pos = glam::Vec3::new(obj.position.x, obj.position.y, obj.position.z);
        self.host_player_look_at(pos);
    }

    /// Retail TAKE_SCREENSHOT (KEY_F12).
    pub(super) fn take_screenshot_hotkey(&mut self) {
        #[cfg(gpui_menu_native)]
        let profile = self.gpui_menu.as_ref().and_then(|host| host.screenshot_directory());
        #[cfg(not(gpui_menu_native))]
        let profile: Option<std::path::PathBuf> = None;
        let dir = profile
            .filter(|path| std::fs::create_dir_all(path).is_ok())
            .unwrap_or_else(|| std::env::temp_dir().join("generals_screenshots"));
        if let Err(error) = std::fs::create_dir_all(&dir) {
            log::warn!("Cannot create screenshot directory {}: {error}", dir.display());
            return;
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = dir.join(format!("screenshot_{stamp}.png"));
        self.ww3d.lock().make_screenshot(&path);
        // C++ CommandXlat MSG_META_TAKE_SCREENSHOT only takeScreenShot().
        info!("screenshot queued to {}", path.display());
    }

    #[cfg(feature = "game_client")]
    pub(super) fn communicator_accepts_key(&self) -> bool {
        if self.current_state != GameState::InGame
            || (self.game_logic.isInNetworkGame() && !self.control_bar.native_hud())
            || self.chat_panel.is_open()
            || self.control_bar.get_science_state().is_visible
            || self.game_client.quit_menu_visible()
        {
            return false;
        }
        self.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
            manager.modal_window().is_none() && !manager.get_focus().is_some_and(|focus| {
                matches!(focus.borrow().widget(), Some(game_client::gui::WindowWidget::TextEntry(_)))
            })
        })
    }

    /// DiplomacyInput handles Escape with HideDiplomacy, never ToggleDiplomacy.
    #[cfg(feature = "game_client")]
    pub(super) fn dismiss_communicator(&mut self) {
        let result = self.with_receiving_menu_effects(|effects| {
            effects.with_manager(|manager, effects| {
                game_client::gui::callbacks::hide_diplomacy(false, manager, effects)
                    .map_err(|error| error.to_string())
            })
        });
        if let Err(error) = result.and_then(|result| result) {
            log::warn!("Could not close the briefing window: {error}");
        }
    }

    /// CommandXlat MSG_META_DIPLOMACY and PopupCommunicator share one window.
    pub(super) fn toggle_diplomacy_panel_hotkey(&mut self) {
        #[cfg(feature = "game_client")]
        if self.control_bar.native_hud() || !self.game_logic.isInNetworkGame() {
            let result = self.with_receiving_menu_effects(|effects| {
                effects.with_manager(|manager, effects| {
                    game_client::gui::callbacks::toggle_diplomacy(false, manager, effects, None)
                        .map_err(|error| error.to_string())
                })
            });
            if let Err(error) = result.and_then(|result| result) {
                log::warn!("Could not toggle the briefing window: {error}");
            }
            return;
        }
        self.sync_diplomacy_panel_from_world();
        self.diplomacy_panel.toggle();
    }

    pub(super) fn sync_diplomacy_panel_from_world(&mut self) {
        use crate::ui::{DiplomacyPlayerEntry, DiplomacyPlayerStatus, DiplomacyRelation};
        let local_id = self.current_player_id as i32;
        self.diplomacy_panel.set_local_player_id(local_id);
        let mut rows = Vec::new();
        // Presentation freeze owns diplomacy roster residual when installed.
        let players = self.presentation_or_boot_diplomacy_players();
        let local_team = players
            .iter()
            .find(|x| x.id == self.current_player_id)
            .map(|x| x.team);
        for p in &players {
            let status = if p.is_alive {
                DiplomacyPlayerStatus::Active
            } else {
                DiplomacyPlayerStatus::Defeated
            };
            let relationship = if p.id == self.current_player_id {
                DiplomacyRelation::Allied
            } else if local_team == Some(p.team) {
                DiplomacyRelation::Allied
            } else {
                DiplomacyRelation::Enemy
            };
            rows.push(DiplomacyPlayerEntry {
                player_id: p.id as i32,
                name: p.name.clone(),
                side: format!("{:?}", p.team),
                team: match p.team {
                    crate::game_logic::Team::USA => 0,
                    crate::game_logic::Team::China => 1,
                    crate::game_logic::Team::GLA => 2,
                    _ => -1,
                },
                status,
                relationship,
                is_muted: false,
            });
        }
        self.diplomacy_panel.set_players(rows);
        // Keep panel layout in sync with window.
        let (w, h) = super::types::logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
        self.diplomacy_panel.resize(w, h);
    }

    /// Retail CAMERA_RESET (KEY_KP5).
    pub(super) fn reset_camera_view_hotkey(&mut self) {
        // C++ InGameUI.cpp:4139-4143 resetCamera at the *current* look-at.
        // Do not retarget the command center / team base.
        let stay = self.game_logic.session_view.target;
        self.reset_camera_pose_in_place();
        info!("CAMERA_RESET residual in-place -> {:?}", stay);
    }
}

fn command_map_binds_host(name: &str) -> bool {
    #[cfg(feature = "game_client")]
    {
        game_client::message_stream::meta_event::command_map_binds(name)
    }
    #[cfg(not(feature = "game_client"))]
    {
        let _ = name;
        false
    }
}

/// Retail CommandMap SAVE_VIEW1..8 / VIEW_VIEW1..8 slot (0-based).
fn command_map_view_slot(prefix: &str, name: &str) -> Option<usize> {
    let rest = name.strip_prefix(prefix)?;
    let slot: usize = rest.parse().ok()?;
    (1..=8).contains(&slot).then_some(slot - 1)
}

/// CommandXlat's disabled-input passthrough for keyboard-generated metas.
/// Internal system messages (CRC/frame tick/replay camera/destroy group) never
/// arrive here as hotkeys; they bypass this router through their host owners.
pub(super) fn disabled_input_command_map_is_system(name: &str) -> bool {
    matches!(
        name.to_ascii_uppercase().as_str(),
        "OPTIONS" | "CLEAR_GAME_DATA"
    )
}

fn physical_gameplay_character(physical: Option<&winit::keyboard::PhysicalKey>) -> Option<char> {
    use winit::keyboard::{KeyCode, PhysicalKey};
    let Some(PhysicalKey::Code(code)) = physical else {
        return None;
    };
    Some(match code {
        KeyCode::KeyA => 'A',
        KeyCode::KeyB => 'B',
        KeyCode::KeyC => 'C',
        KeyCode::KeyD => 'D',
        KeyCode::KeyE => 'E',
        KeyCode::KeyF => 'F',
        KeyCode::KeyG => 'G',
        KeyCode::KeyH => 'H',
        KeyCode::KeyI => 'I',
        KeyCode::KeyJ => 'J',
        KeyCode::KeyK => 'K',
        KeyCode::KeyL => 'L',
        KeyCode::KeyM => 'M',
        KeyCode::KeyN => 'N',
        KeyCode::KeyO => 'O',
        KeyCode::KeyP => 'P',
        KeyCode::KeyQ => 'Q',
        KeyCode::KeyR => 'R',
        KeyCode::KeyS => 'S',
        KeyCode::KeyT => 'T',
        KeyCode::KeyU => 'U',
        KeyCode::KeyV => 'V',
        KeyCode::KeyW => 'W',
        KeyCode::KeyX => 'X',
        KeyCode::KeyY => 'Y',
        KeyCode::KeyZ => 'Z',
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        _ => return None,
    })
}

fn fallback_gameplay_key(
    key: &winit::keyboard::Key,
    physical: Option<&winit::keyboard::PhysicalKey>,
) -> winit::keyboard::Key {
    physical_gameplay_character(physical)
        .map(|ch| winit::keyboard::Key::Character(ch.to_string().into()))
        .unwrap_or_else(|| key.clone())
}

fn os_key_to_command_map_vk(
    key: &winit::keyboard::Key,
    physical: Option<&winit::keyboard::PhysicalKey>,
) -> Option<u32> {
    use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
    if let Some(ch) = physical_gameplay_character(physical) {
        return Some(ch as u32);
    }
    if let Some(PhysicalKey::Code(code)) = physical {
        let from_physical = match code {
            KeyCode::Numpad0 => Some(0x60),
            KeyCode::Numpad1 => Some(0x61),
            KeyCode::Numpad2 => Some(0x62),
            KeyCode::Numpad3 => Some(0x63),
            KeyCode::Numpad4 => Some(0x64),
            KeyCode::Numpad5 => Some(0x65),
            KeyCode::Numpad6 => Some(0x66),
            KeyCode::Numpad7 => Some(0x67),
            KeyCode::Numpad8 => Some(0x68),
            KeyCode::Numpad9 => Some(0x69),
            KeyCode::NumpadDecimal => Some(0x6E),
            KeyCode::NumpadMultiply => Some(0x6A),
            KeyCode::NumpadSubtract => Some(0x6D),
            KeyCode::NumpadAdd => Some(0x6B),
            KeyCode::NumpadDivide => Some(0x6F),
            KeyCode::NumpadEnter => Some(0x0D),
            KeyCode::Minus => Some(0xBD),
            KeyCode::Equal => Some(0xBB),
            KeyCode::BracketLeft => Some(0xDB),
            KeyCode::BracketRight => Some(0xDD),
            KeyCode::Semicolon => Some(0xBA),
            KeyCode::Quote => Some(0xDE),
            KeyCode::Backquote => Some(0xC0),
            KeyCode::Backslash => Some(0xDC),
            KeyCode::Comma => Some(0xBC),
            KeyCode::Period => Some(0xBE),
            KeyCode::Slash => Some(0xBF),
            KeyCode::Insert => Some(0x2D),
            _ => None,
        };
        if from_physical.is_some() {
            return from_physical;
        }
    }
    match key {
        Key::Character(c) => {
            let raw = c.as_str();
            let ch = raw.chars().next()?.to_ascii_uppercase();
            if ch.is_ascii_alphanumeric() {
                Some(ch as u32)
            } else {
                match raw {
                    "," | "<" => Some(0xBC),
                    "." | ">" => Some(0xBE),
                    "-" | "_" => Some(0xBD),
                    "=" | "+" => Some(0xBB),
                    "[" | "{" => Some(0xDB),
                    "]" | "}" => Some(0xDD),
                    ";" | ":" => Some(0xBA),
                    "'" | "\"" => Some(0xDE),
                    "`" | "~" => Some(0xC0),
                    "\\" | "|" => Some(0xDC),
                    "/" | "?" => Some(0xBF),
                    _ => None,
                }
            }
        }
        Key::Named(NamedKey::Space) => Some(0x20),
        Key::Named(NamedKey::Enter) => Some(0x0D),
        Key::Named(NamedKey::Escape) => Some(0x1B),
        Key::Named(NamedKey::Tab) => Some(0x09),
        Key::Named(NamedKey::Backspace) => Some(0x08),
        Key::Named(NamedKey::Delete) => Some(0x2E),
        Key::Named(NamedKey::Home) => Some(0x24),
        Key::Named(NamedKey::End) => Some(0x23),
        Key::Named(NamedKey::PageUp) => Some(0x21),
        Key::Named(NamedKey::PageDown) => Some(0x22),
        Key::Named(NamedKey::ArrowLeft) => Some(0x25),
        Key::Named(NamedKey::ArrowUp) => Some(0x26),
        Key::Named(NamedKey::ArrowRight) => Some(0x27),
        Key::Named(NamedKey::ArrowDown) => Some(0x28),
        Key::Named(NamedKey::F1) => Some(0x70),
        Key::Named(NamedKey::F2) => Some(0x71),
        Key::Named(NamedKey::F3) => Some(0x72),
        Key::Named(NamedKey::F4) => Some(0x73),
        Key::Named(NamedKey::F5) => Some(0x74),
        Key::Named(NamedKey::F6) => Some(0x75),
        Key::Named(NamedKey::F7) => Some(0x76),
        Key::Named(NamedKey::F8) => Some(0x77),
        Key::Named(NamedKey::F9) => Some(0x78),
        Key::Named(NamedKey::F10) => Some(0x79),
        Key::Named(NamedKey::F11) => Some(0x7A),
        Key::Named(NamedKey::F12) => Some(0x7B),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        disabled_input_command_map_is_system, fallback_gameplay_key, os_key_to_command_map_vk,
    };
    use winit::keyboard::{Key, KeyCode, PhysicalKey};

    #[test]
    fn delete_shortcut_only_cancels_production_outside_queue_mode() {
        use super::{ProductionCancel, delete_shortcut};
        assert_eq!(delete_shortcut(false, false), Some(ProductionCancel::Head));
        assert_eq!(delete_shortcut(true, false), Some(ProductionCancel::All));
        for ctrl in [false, true] {
            assert_eq!(delete_shortcut(ctrl, true), None);
        }
    }

    #[test]
    fn modern_group_center_keeps_the_squad_in_view_when_a_scout_splits_off() {
        use glam::Vec3;
        let squad = vec![-Vec3::X * 10., Vec3::X * 10., Vec3::Z * 1000.];
        assert_eq!(super::modern_group_center(squad, 100.), Some(Vec3::ZERO));
        assert_eq!(super::modern_group_center(vec![Vec3::NAN], 100.), None);
    }

    #[test]
    fn modern_group_center_never_jumps_between_two_distant_wings() {
        use glam::Vec3;
        let wings = vec![Vec3::X * 1000., Vec3::ZERO];
        assert_eq!(super::modern_group_center(wings, 100.), Some(Vec3::ZERO));
    }

    #[test]
    fn modern_group_shortcuts_preserve_selection_and_squads_when_members_are_unavailable() {
        use super::{GroupRecall, modern_group_assignment, modern_group_recall};
        use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;

        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        world.add_player(Player::new(1, Team::USA, "Other", false));
        let mut unit = ThingTemplate::new("Scout");
        unit.set_health(100.).add_kind_of(KindOf::Selectable);
        world.templates.insert(unit.name.clone(), unit);
        let [lead, wing, passenger, enemy] = [0, 0, 0, 1].map(|owner| {
            world.create_object_for_player("Scout", owner, glam::Vec3::ZERO).unwrap()
        });
        world.host_object_mut(passenger).unwrap().contained_by = Some(wing);
        let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let squad = [wing, passenger, lead, enemy, wing];
        let visible = [wing, lead];
        assert_eq!(modern_group_assignment(&frame, &[]), Some(vec![]));
        assert_eq!(modern_group_assignment(&frame, &[enemy, passenger]), None);
        assert_eq!(modern_group_assignment(&frame, &squad), Some(visible.to_vec()));

        assert_eq!(modern_group_recall(&frame, &[], &visible, false), GroupRecall::Unavailable);
        assert_eq!(modern_group_recall(&frame, &[enemy, passenger], &visible, true), GroupRecall::Unavailable);
        assert_eq!(modern_group_recall(&frame, &squad, &[lead], false), GroupRecall::SelectMembers(visible.to_vec()));
        assert_eq!(modern_group_recall(&frame, &squad, &visible, true), GroupRecall::Focus(visible.to_vec()));
        assert_eq!(modern_group_recall(&frame, &visible, &[lead], true), GroupRecall::SelectTeam);
        assert_eq!(modern_group_recall(&frame, &visible, &visible, false), GroupRecall::SelectTeam);
    }

    #[test]
    fn modern_control_groups_only_change_ctrl_shift_number() {
        use super::{ControlGroupAction::*, control_group_action};
        for modern in [false, true] {
            assert_eq!(control_group_action(modern, false, false, false), Select);
            assert_eq!(control_group_action(modern, false, false, true), View);
            assert_eq!(control_group_action(modern, false, true, false), AddToSelection);
            assert_eq!(control_group_action(modern, false, true, true), AddToSelection);
            assert_eq!(control_group_action(modern, true, false, false), Assign);
            assert_eq!(control_group_action(modern, true, false, true), Assign);
            assert_eq!(control_group_action(modern, true, true, true), Assign);
            assert_eq!(
                control_group_action(modern, true, true, false),
                if modern { Reinforce } else { Assign }
            );
        }
    }

    #[test]
    fn disabled_input_passthrough_is_limited_to_system_metas() {
        assert!(disabled_input_command_map_is_system("OPTIONS"));
        assert!(disabled_input_command_map_is_system("clear_game_data"));
        assert!(!disabled_input_command_map_is_system("STOP"));
        assert!(!disabled_input_command_map_is_system("CAMERA_RESET"));
        assert!(!disabled_input_command_map_is_system("SELECT_ALL"));
    }

    #[test]
    fn os_key_maps_numpad_and_oem_punctuation_to_command_map_vks() {
        let kp5 = PhysicalKey::Code(KeyCode::Numpad5);
        assert_eq!(
            os_key_to_command_map_vk(&Key::Character("5".into()), Some(&kp5)),
            Some(0x65),
            "Numpad5 is KEY_KP5, not KEY_5"
        );
        assert_eq!(
            os_key_to_command_map_vk(&Key::Character("5".into()), None),
            Some(0x35),
            "logical 5 without physical stays KEY_5"
        );
        let comma = PhysicalKey::Code(KeyCode::Comma);
        assert_eq!(
            os_key_to_command_map_vk(&Key::Character(",".into()), Some(&comma)),
            Some(0xBC)
        );
        assert_eq!(
            os_key_to_command_map_vk(&Key::Character("-".into()), None),
            Some(0xBD)
        );
        assert_eq!(
            os_key_to_command_map_vk(&Key::Character("[".into()), None),
            Some(0xDB)
        );
    }

    #[test]
    fn command_map_letters_follow_retail_physical_keys_across_layouts() {
        let physical_a = PhysicalKey::Code(KeyCode::KeyA);
        assert_eq!(
            os_key_to_command_map_vk(&Key::Character("q".into()), Some(&physical_a)),
            Some(b'A' as u32),
            "retail KEY_A is the physical DirectInput key, regardless of the typed character"
        );
        let physical_one = PhysicalKey::Code(KeyCode::Digit1);
        assert_eq!(
            os_key_to_command_map_vk(&Key::Character("&".into()), Some(&physical_one)),
            Some(b'1' as u32),
            "retail KEY_1 is the number-row scan code"
        );
    }

    #[test]
    fn fallback_gameplay_orders_follow_physical_keys_but_text_stays_logical() {
        let typed = Key::Character("d".into());
        let physical_stop = PhysicalKey::Code(KeyCode::KeyS);
        assert_eq!(
            fallback_gameplay_key(&typed, Some(&physical_stop)),
            Key::Character("S".into()),
            "retail DIK_S must dispatch Stop rather than the typed D/Deploy fallback"
        );
        assert_eq!(typed, Key::Character("d".into()));
        assert_eq!(fallback_gameplay_key(&typed, None), typed);

        let typed_digit = Key::Character("&".into());
        let physical_one = PhysicalKey::Code(KeyCode::Digit1);
        assert_eq!(
            fallback_gameplay_key(&typed_digit, Some(&physical_one)),
            Key::Character("1".into()),
            "number-row control groups use KEY_1 even when the layout types '&'"
        );
        let numpad_five = PhysicalKey::Code(KeyCode::Numpad5);
        assert_eq!(
            fallback_gameplay_key(&Key::Character("5".into()), Some(&numpad_five)),
            Key::Character("5".into()),
            "numpad remains a separate CommandMap key"
        );
    }

    #[test]
    fn command_map_view_slot_parses_save_and_view() {
        assert_eq!(
            super::command_map_view_slot("SAVE_VIEW", "SAVE_VIEW1"),
            Some(0)
        );
        assert_eq!(
            super::command_map_view_slot("SAVE_VIEW", "SAVE_VIEW8"),
            Some(7)
        );
        assert_eq!(
            super::command_map_view_slot("VIEW_VIEW", "VIEW_VIEW4"),
            Some(3)
        );
        assert_eq!(
            super::command_map_view_slot("VIEW_VIEW", "VIEW_LAST_RADAR_EVENT"),
            None
        );
        assert_eq!(
            super::command_map_view_slot("SAVE_VIEW", "SAVE_VIEW9"),
            None
        );
        assert_eq!(super::command_map_view_slot("SAVE_VIEW", "SAVE_VIEW"), None);
    }
}
