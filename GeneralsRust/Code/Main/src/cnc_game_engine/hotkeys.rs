#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use super::input::KeyRelease;
use crate::command_system::ModifierKeys;
use winit::keyboard::PhysicalKey;

mod keyboard;
use keyboard::{fallback_gameplay_key, os_key_to_command_map_vk};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HeldAction {
    RotateLeft,
    RotateRight,
    ZoomIn,
    ZoomOut,
    ForceAttack,
    ForceMove,
}

impl HeldAction {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "CAMERA_ROTATE_LEFT" => Self::RotateLeft,
            "CAMERA_ROTATE_RIGHT" => Self::RotateRight,
            "CAMERA_ZOOM_IN" => Self::ZoomIn,
            "CAMERA_ZOOM_OUT" => Self::ZoomOut,
            "FORCEATTACK" => Self::ForceAttack,
            "FORCEMOVE" => Self::ForceMove,
            _ => return None,
        })
    }
}

impl CnCGameEngine {
    pub(super) fn set_held_action(&mut self, action: HeldAction, held: bool) {
        match action {
            HeldAction::RotateLeft => self.camera.rotate_left_held = held,
            HeldAction::RotateRight => self.camera.rotate_right_held = held,
            HeldAction::ZoomIn => self.camera.zoom_in_held = held,
            HeldAction::ZoomOut => self.camera.zoom_out_held = held,
            HeldAction::ForceAttack => self.keyboard.meta_force_attack_held = held,
            HeldAction::ForceMove => self.keyboard.meta_force_move_held = held,
        }
    }
}

/// A physical camera key is a fallback only. A custom key-up binding also
/// owns the press, otherwise the camera would move until that action fired.
pub(super) fn keypad_camera_fallback(
    key: &winit::keyboard::PhysicalKey,
    bound: impl FnOnce(&str) -> bool,
) -> Option<HeldAction> {
    use winit::keyboard::{KeyCode::*, PhysicalKey};
    let PhysicalKey::Code(code) = *key else { return None };
    let (action, name) = match code {
        Numpad4 => (HeldAction::RotateLeft, "BEGIN_CAMERA_ROTATE_LEFT"),
        Numpad6 => (HeldAction::RotateRight, "BEGIN_CAMERA_ROTATE_RIGHT"),
        Numpad8 => (HeldAction::ZoomIn, "BEGIN_CAMERA_ZOOM_IN"),
        Numpad2 => (HeldAction::ZoomOut, "BEGIN_CAMERA_ZOOM_OUT"),
        _ => return None,
    };
    (!bound(name)).then_some(action)
}

/// H, T and Z have both modified and unmodified actions. Resolve their Alt
/// variants first so a less specific binding cannot swallow them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AltShortcut {
    HealthBars,
    Gathering,
    Attacking,
    TrackSelection,
    ClearWaypoints,
}

fn alt_shortcut(key: char, ctrl: bool, shift: bool) -> Option<AltShortcut> {
    match (key.to_ascii_lowercase(), ctrl, shift) {
        ('h', false, _) => Some(AltShortcut::HealthBars),
        ('h', true, _) => Some(AltShortcut::Gathering),
        ('t', true, false) => Some(AltShortcut::Attacking),
        ('t', true, true) => Some(AltShortcut::TrackSelection),
        ('z', false, _) => Some(AltShortcut::ClearWaypoints),
        _ => None,
    }
}

/// Fallback buttons which need no world queries. Shift may be held to queue
/// ordinary unit orders. Single-use actions reserve their unmodified key.
fn unit_button(key: char, mods: ModifierKeys) -> Option<&'static str> {
    if mods.ctrl {
        return None;
    }
    Some(match key {
        'a' if mods.alt => "Command_AttitudeAggressive",
        's' if mods.alt => "Command_AttitudeSleep",
        'd' if mods.alt => "Command_AttitudePassive",
        'd' => "Command_Deploy",
        'u' if mods.alt => "Command_ReturnSupplies",
        'u' => "Command_Evacuate",
        'r' if mods.alt => "Command_ReturnToBase",
        'r' => "Command_Repair",
        'y' => "Command_SetRallyPoint",
        'o' => "Command_ToggleOvercharge",
        'c' if mods.alt => "Command_CombatDrop",
        'g' if !mods.alt => "Command_Guard",
        'x' if mods.alt => "Command_ClearMines",
        'w' if mods.alt => "Command_SwitchWeapons",
        'i' if mods.alt => "Command_HackInternet",
        'm' if mods.alt => "Command_CleanupArea",
        'b' if mods.alt => "Command_DemoTertiarySuicide",
        'v' if !mods.alt && !mods.shift => "Command_DoSpecialPower",
        'n' if !mods.alt && !mods.shift => "Command_DetonateRemoteDemoCharges",
        'c' if !mods.alt && !mods.shift => "Command_CaptureBuilding",
        _ => return None,
    })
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
        let ctrl_down = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control));
        let shift_down = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift));
        let alt_down = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt));

        let action = control_group_action(self.modern_camera_enabled(), ctrl_down, shift_down, alt_down);
        match action {
            ControlGroupAction::Assign => self.create_control_group(group_num, false),
            ControlGroupAction::Reinforce if self.feed_group_from_factory(group_num) => {}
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
            self.game_logic.timing.replay_pending.record_team_slot_owned(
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
    /// The simulation filters group membership before the camera chooses
    /// the last member with a live position in this presentation.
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
        let view = &self.game_logic.view.session_view;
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
            self.selection.last_control_group_select,
            Some((g, t)) if g == group_num && now.saturating_sub(t) < DOUBLE_TAP_FRAMES
        );
        self.selection.last_control_group_select = Some((group_num, now));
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
            self.selection.last_control_group_select = None;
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
                // Record the actual edited roster so playback and the next
                // order see exactly the same units as the selection tray.
                self.host_set_selection_no_sound(self.current_player_id, selection);
                self.play_sound_effect(SoundType::Select);
            }
            // Shift+1 then 1 requests two different selections. Only treat
            // two plain presses of the same digit as a camera shortcut.
            self.selection.last_control_group_select = None;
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
            // Mirror the filtered squad without appending existing members.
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
            self.selection.last_control_group_select = None;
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
            match modern_group_recall(frame, &stored, &self.selection.selected_objects, double_tap) {
                GroupRecall::Unavailable => {
                    self.selection.last_control_group_select = None;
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
                    group_num, self.game_logic.view.session_view.target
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

    // Lookup and fallback must consult the same instance's keyboard map.
    fn command_map_binds_host(&self, name: &str) -> bool {
        #[cfg(feature = "game_client")]
        {
            self.control.game_client.meta_map().binds_command(name)
        }
        #[cfg(not(feature = "game_client"))]
        {
            false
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
        if self.control.chat_panel.is_open() {
            self.route_key_to_chat_panel(key);
        } else if !os_repeat {
            self.route_mapped_press(key, physical)?;
        }
        Ok(())
    }

    pub(super) fn route_mapped_press(
        &mut self,
        key: &Key,
        physical: Option<PhysicalKey>,
    ) -> Result<KeyRelease, String> {
        let physical = physical.as_ref();
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            return self.route_shell_press(key, physical);
        }
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        if !self.control.chat_panel.is_open() && self.rewind_key(key) {
            return Ok(KeyRelease::None);
        }
        // A visible Diplomacy.wnd can decline focus. Give its Escape handler
        // the same precedence over OPTIONS that WindowXlat normally provides.
        #[cfg(feature = "game_client")]
        if matches!(key, Key::Named(NamedKey::Escape))
            && self.communicator_accepts_key()
            && self.control.game_client.diplomacy().is_active()
        {
            self.dismiss_communicator();
            return Ok(KeyRelease::None);
        }

        let mods = ModifierKeys {
            ctrl: self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control)),
            shift: self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift)),
            alt: self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt)),
        };
        if !self.lookat_input_enabled() {
            return self.route_disabled_press(key, physical, mods);
        }
        if let Some(release) = self.route_configured_press(key, physical)? {
            return Ok(release);
        }
        let plain = !mods.ctrl && !mods.shift && !mods.alt;
        if plain
            && let Some(physical) = physical
            && let Some(release) = self.route_keypad_press(physical)
        {
            return Ok(release);
        }

        // Only gameplay fallbacks use the DirectInput key position. Remaps
        // and chat above use their own keyboard and text conventions.
        let key = fallback_gameplay_key(key, physical);
        let handled = match &key {
            Key::Named(named) => self.route_named_shortcut(*named, mods)?,
            Key::Character(text) if text.len() == 1 => {
                let letter = char::from(text.as_bytes()[0]).to_ascii_lowercase();
                self.route_character_shortcut(letter, mods)?
            }
            _ => false,
        };
        Ok(if !handled && plain {
            KeyRelease::Hud
        } else {
            KeyRelease::None
        })
    }

    fn route_shell_press(
        &mut self,
        key: &Key,
        physical: Option<&PhysicalKey>,
    ) -> Result<KeyRelease, String> {
        if let Some(name) = self.lookup_command_map_remap(key, physical, true, true)
            && self.dispatch_mapped_command(&name)?
        {
            return Ok(KeyRelease::None);
        }
        if let Some(name) = self.lookup_command_map_remap(key, physical, true, false) {
            return Ok(KeyRelease::Command(name));
        }
        match key {
            Key::Character(c) if c == "m" || c == "M" => {
                self.toggle_background_music();
            }

            Key::Named(NamedKey::F11) => self.toggle_fullscreen_hotkey(),
            Key::Named(NamedKey::Escape) => {
                // C++ UseableIn SHELL: Escape is WindowXlat / menu
                // navigation, never MSG_META_OPTIONS app-quit.
                info!("Escape pressed in Menu/Loading — GUI navigation only");
            }
            _ => {}
        }

        Ok(KeyRelease::None)
    }

    // C++ CommandXlat.cpp:2322-2326. Disabled gameplay still accepts system
    // commands and the host pause key when the pause itself gated input.
    fn route_disabled_press(
        &mut self,
        key: &Key,
        physical: Option<&PhysicalKey>,
        mods: ModifierKeys,
    ) -> Result<KeyRelease, String> {
        let options_system_input = matches!(key, Key::Named(NamedKey::Escape))
            || self
                .lookup_command_map_remap(key, physical, false, true)
                .is_some_and(|name| disabled_input_command_map_is_system(&name));
        if options_system_input {
            self.apply_options_system_input()?;
            return Ok(KeyRelease::None);
        }

        if let Some(name) = self
            .lookup_command_map_remap(key, physical, false, false)
            .filter(|name| disabled_input_command_map_is_system(name))
        {
            return Ok(KeyRelease::Command(name));
        }
        let gameplay_key = fallback_gameplay_key(key, physical);
        let resume_pause = self.pause.game_paused
            && matches!(
                &gameplay_key,
                Key::Character(c)
                    if c.eq_ignore_ascii_case("p")
                        && !mods.ctrl
                        && !mods.alt
            );
        if resume_pause {
            if matches!(self.transition.current_state, GameState::Paused) {
                self.request_state_change(GameState::InGame);
            } else {
                self.toggle_pause()?;
            }
        }

        Ok(KeyRelease::None)
    }

    /// A handled key-down or configured key-up owns the press. Only an
    /// unclaimed chord may reach the physical keyboard fallbacks.
    fn route_configured_press(
        &mut self,
        key: &Key,
        physical: Option<&PhysicalKey>,
    ) -> Result<Option<KeyRelease>, String> {
        if let Some(name) = self.lookup_command_map_remap(key, physical, false, true) {
            if let Some(held) = name
                .to_ascii_uppercase()
                .strip_prefix("BEGIN_")
                .and_then(HeldAction::from_name)
            {
                self.set_held_action(held, true);
                return Ok(Some(KeyRelease::Hold(held)));
            }
            if self.dispatch_mapped_command(&name)? {
                return Ok(Some(KeyRelease::None));
            }
        }
        Ok(self
            .lookup_command_map_remap(key, physical, false, false)
            .map(KeyRelease::Command))
    }

    fn route_keypad_press(&mut self, physical: &PhysicalKey) -> Option<KeyRelease> {
        if let Some(action) =
            keypad_camera_fallback(physical, |name| self.command_map_binds_host(name))
        {
            self.set_held_action(action, true);
            return Some(KeyRelease::Hold(action));
        }
        // NumLock changes the logical Numpad5 key between Clear and "5".
        if matches!(
            physical,
            PhysicalKey::Code(winit::keyboard::KeyCode::Numpad5)
        ) && !self.command_map_binds_host("CAMERA_RESET")
        {
            self.reset_camera_view_hotkey();
            return Some(KeyRelease::None);
        }
        None
    }

    fn toggle_fullscreen_hotkey(&mut self) {
        let current_fullscreen = self.application.window.fullscreen().is_some();
        if let Err(e) = self.set_fullscreen(!current_fullscreen) {
            error!("Failed to toggle fullscreen: {}", e);
        } else {
            info!("Toggled fullscreen mode: {}", !current_fullscreen);
        }
    }

    fn escape_from_game(&mut self) -> Result<(), String> {
        // C++ MSG_META_OPTIONS always ToggleQuitMenu (CommandXlat.cpp:3091).
        // Placement/pending commands cancel via RMB, not OPTIONS.
        match self.transition.current_state {
            GameState::InGame => {
                if self.control.chat_panel.is_open() {
                    self.control.chat_panel.close();
                    info!("Escape closed chat residual");
                } else if self.control.diplomacy_panel.is_active() {
                    self.control.diplomacy_panel.close();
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

        Ok(())
    }

    fn route_named_shortcut(&mut self, key: NamedKey, mods: ModifierKeys) -> Result<bool, String> {
        match key {
            NamedKey::Space => {
                // Retail CommandMap VIEW_LAST_RADAR_EVENT KEY_SPACE.
                // Pause remains on P. C++ has no Alt+Space center binding.
                if !self.command_map_binds_host("VIEW_LAST_RADAR_EVENT") {
                    self.issue_named_command_from_ui("Command_ViewLastRadarEvent");
                }
            }
            NamedKey::Delete => {
                let cancelled = match delete_shortcut(mods.ctrl, mods.shift) {
                    None => return Ok(true),
                    Some(ProductionCancel::Head) => self.cancel_selected_production_queue_head(),
                    Some(ProductionCancel::All) => self.cancel_all_selected_production(),
                };
                // CommandXlat.cpp:3082-3090, DELETE_BEACON fallback.
                if !cancelled
                    && !self.command_map_binds_host("DELETE_BEACON")
                    && self.host_command_xlat_multiplayer_meta()
                {
                    self.issue_named_command_from_ui("Command_RemoveBeacon");
                }
            }
            NamedKey::Tab if mods.ctrl && mods.shift => {
                // Cycle control groups (Ctrl+Shift+Tab).
                let backwards = mods.alt;
                self.cycle_control_group_selection(backwards);
            }
            NamedKey::Tab if !mods.ctrl => {
                // Retail CommandMap DIPLOMACY KEY_TAB.
                if !self.command_map_binds_host("DIPLOMACY") {
                    self.toggle_diplomacy_panel_hotkey();
                }
            }
            NamedKey::F1 => self.handle_camera_view_hotkey(0),
            NamedKey::F2 => self.handle_camera_view_hotkey(1),
            NamedKey::F3 => self.handle_camera_view_hotkey(2),
            NamedKey::F4 => self.handle_camera_view_hotkey(3),
            NamedKey::F5 => self.handle_camera_view_hotkey(4),
            NamedKey::F6 => self.handle_camera_view_hotkey(5),
            NamedKey::F7 => self.handle_camera_view_hotkey(6),
            NamedKey::F8 => self.handle_camera_view_hotkey(7),
            NamedKey::ArrowRight if mods.ctrl && mods.alt => {
                // Damaged structure cycle (Ctrl+Alt+Right).
                self.cycle_damaged_structure_selection(1);
            }
            NamedKey::ArrowLeft if mods.ctrl && mods.alt => {
                // Damaged structure cycle (Ctrl+Alt+Left).
                self.cycle_damaged_structure_selection(-1);
            }
            NamedKey::ArrowRight if mods.ctrl => {
                // Retail SELECT_NEXT_UNIT Ctrl+Right.
                self.cycle_friendly_selection(1);
            }
            NamedKey::ArrowLeft if mods.ctrl => {
                // Retail SELECT_PREV_UNIT Ctrl+Left.
                self.cycle_friendly_selection(-1);
            }
            NamedKey::ArrowUp if mods.ctrl && mods.alt => {
                // Damaged unit cycle (Ctrl+Alt+Up).
                self.cycle_damaged_unit_selection(1);
            }
            NamedKey::ArrowDown if mods.ctrl && mods.alt => {
                // Damaged unit cycle (Ctrl+Alt+Down).
                self.cycle_damaged_unit_selection(-1);
            }
            NamedKey::ArrowUp if mods.ctrl => {
                // Retail SELECT_NEXT_WORKER Ctrl+Up.
                self.cycle_friendly_worker_selection(1);
            }
            NamedKey::ArrowDown if mods.ctrl => {
                // Retail SELECT_PREV_WORKER Ctrl+Down.
                self.cycle_friendly_worker_selection(-1);
            }
            NamedKey::F9 => {
                // Retail CommandMap TOGGLE_CONTROL_BAR KEY_F9.
                // C++ CommandXlat.cpp:3144 F9 -> MSG_META_TOGGLE_CONTROL_BAR
                // -> WND ToggleControlBar; :3156-3170 no-op in playback.
                if !self.command_map_binds_host("TOGGLE_CONTROL_BAR")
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
            NamedKey::Enter => {
                // Retail CommandMap CHAT_EVERYONE KEY_ENTER.
                if !self.command_map_binds_host("CHAT_EVERYONE")
                    && self.host_command_xlat_multiplayer_meta()
                {
                    self.open_chat_hotkey(crate::ui::ChatTarget::All);
                }
            }
            NamedKey::Backspace => {
                if mods.ctrl && mods.shift {
                    // Retail DEMO_INSTANT_QUIT Shift+Ctrl+Backspace.
                    info!("DEMO_INSTANT_QUIT residual — exiting");
                    self.request_state_change(GameState::Exiting);
                } else if !self.command_map_binds_host("CHAT_ALLIES")
                    && self.host_command_xlat_multiplayer_meta()
                {
                    self.open_chat_hotkey(crate::ui::ChatTarget::Allies);
                }
            }
            NamedKey::F12 => {
                // Retail CommandMap TAKE_SCREENSHOT KEY_F12.
                if !self.command_map_binds_host("TAKE_SCREENSHOT") {
                    self.take_screenshot_hotkey();
                }
            }

            NamedKey::Escape => self.escape_from_game()?,
            NamedKey::F11 => self.toggle_fullscreen_hotkey(),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Ctrl+Alt roster shortcuts take precedence over broader Ctrl commands.
    fn select_by_category_shortcut(&mut self, key: char) -> bool {
        match key {
            'a' => self.select_all_friendly_on_screen(),
            'b' => self.select_all_constructing_workers(),
            'e' => self.select_all_friendly_veterans(),
            'g' => self.select_all_friendly_guarding(),
            'i' => self.select_idle_harvesters(),
            'j' => self.select_all_occupied_transports(),
            'k' => self.select_all_friendly_stealthed(),
            'm' => self.select_all_friendly_moving(),
            'p' => self.cycle_busy_producer_selection(1),
            'q' => self.select_all_friendly_combat(),
            'r' => self.select_all_repairing_units(),
            's' => self.select_all_friendly_structures(),
            'u' => self.select_all_garrisoned_structures(),
            'v' => self.cycle_ready_special_power_structure(1),
            'w' => self.select_all_docked_aircraft(),
            'y' => self.select_all_friendly_patrolling(),
            _ => return false,
        }
        true
    }

    fn force_attack_ground_at_cursor(&mut self) {
        let selected = self.ui_selected_ids(self.current_player_id);
        if selected.is_empty() {
            return;
        }
        if self.pointer.is_rmb_scrolling {
            self.update_mouse_world_position();
        }
        let loc = self.pointer.mouse_world_position;
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type: crate::command_system::CommandType::ForceAttackGround { location: loc },
            player_id: self.current_player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: selected,
            modifier_keys: crate::command_system::ModifierKeys {
                ctrl: true,
                shift: false,
                alt: false,
            },
        });
        // C++ CommandXlat MSG_DO_FORCE_ATTACK_GROUND is silent.
    }

    fn route_character_shortcut(&mut self, key: char, mods: ModifierKeys) -> Result<bool, String> {
        let ModifierKeys { ctrl, shift, alt } = mods;
        if alt && let Some(action) = alt_shortcut(key, ctrl, shift) {
            match action {
                AltShortcut::HealthBars => self.toggle_health_bars_hotkey(),
                AltShortcut::Gathering => self.select_all_friendly_gathering(),
                AltShortcut::Attacking => self.select_all_friendly_attacking(),
                AltShortcut::ClearWaypoints => self.clear_selected_path_waypoints(),
                AltShortcut::TrackSelection => {
                    if !self.command_map_binds_host("TOGGLE_CAMERA_TRACKING_DRAWABLE") {
                        self.toggle_camera_tracking_drawable_hotkey();
                    }
                }
            }

            return Ok(true);
        }
        if ctrl && alt && self.select_by_category_shortcut(key) {
            return Ok(true);
        }
        if key == 'r' && !ctrl && !alt && self.tend_squad(shift) {
            return Ok(true);
        }
        if let Some(button) = unit_button(key, mods) {
            self.issue_named_command_from_ui(button);
            return Ok(true);
        }
        match key {
            'a' if !ctrl && !alt => {
                if matches!(
                    self.orders.pending_map_command,
                    Some(PendingMapCommand::AttackMove)
                ) || !self.ui_selected_ids(self.current_player_id).is_empty()
                {
                    self.toggle_attack_move_from_ui();
                }
            }
            'a' if ctrl && shift => self.orders.sticky_auto_attack = !self.orders.sticky_auto_attack,
            't' if !ctrl && !shift && !alt => self.force_attack_ground_at_cursor(),
            'p' if !ctrl && !alt => self.toggle_pause()?,
            'm' if !alt => self.toggle_background_music(),
            'z' if !ctrl && !alt => self.orders.sticky_waypoint_mode = !self.orders.sticky_waypoint_mode,
            'g' if alt && !ctrl => self.try_purchase_next_generals_science(),
            'e' if alt && !ctrl => self.resume_selected_construction(),
            'f' if alt && !ctrl => self.toggle_camera_follow_selection(),
            'i' if ctrl && shift => self.select_all_harvesters(),
            'i' if ctrl => self.select_all_idle_military(),
            '[' | '{' if alt => self.adjust_selected_guard_radius(-15.0),
            ']' | '}' if alt => self.adjust_selected_guard_radius(15.0),
            '[' | '{' => self.cycle_construction_tab(-1),
            ']' | '}' => self.cycle_construction_tab(1),
            '.' | '>' if ctrl && shift => self.stop_all_friendly_units(),
            '.' | '>' if ctrl && alt => self.cycle_idle_military_selection(1),
            ',' | '<' if ctrl && alt => self.cycle_idle_military_selection(-1),
            '.' | '>' if !ctrl => self.host_select_next_idle_worker_from_control_bar(),
            ',' | '<' => self.host_cycle_idle_worker(true),
            's' if ctrl && shift => self.issue_named_command_from_ui("Command_Sell"),
            's' if ctrl => self.quick_save_from_hotkey("Ctrl+S"),
            'l' if ctrl && !shift && !alt => self.quick_load_from_hotkey("Ctrl+L"),
            // Reserve these debug chords only in developer builds.
            'v' if ctrl
                && shift
                && !alt
                && cfg!(any(feature = "dev-tools", feature = "internal")) =>
            {
                self.debug_show_victory(Some(self.current_player_id))
            }
            'l' if ctrl
                && shift
                && !alt
                && cfg!(any(feature = "dev-tools", feature = "internal")) =>
            {
                let winner = self.host_first_opponent_id(self.current_player_id);
                self.debug_show_victory(winner);
            }
            _ => return Ok(self.route_retail_shortcut(key, mods)),
        }
        Ok(true)
    }

    /// A configured command suppresses its old fallback even when the
    /// configured key is different. The old key must not leak to the HUD.
    fn route_retail_shortcut(&mut self, key: char, mods: ModifierKeys) -> bool {
        let ModifierKeys { ctrl, shift, alt } = mods;
        match key {
            's' if !ctrl && !alt => {
                // C++ MSG_META_STOP: stop selected units immediately.
                if !self.command_map_binds_host("STOP") {
                    self.issue_named_command_from_ui("Command_Stop");
                }
            }
            'x' if !ctrl && !alt => {
                // Retail CommandMap SCATTER KEY_X.
                if !self.command_map_binds_host("SCATTER") {
                    self.issue_named_command_from_ui("Command_Scatter");
                }
            }
            'q' if !ctrl => {
                // Retail CommandMap SELECT_ALL KEY_Q.
                if !self.command_map_binds_host("SELECT_ALL") {
                    self.select_all_friendly_units();
                }
            }
            'e' if !ctrl && !alt => {
                // Retail CommandMap SELECT_MATCHING_UNITS KEY_E.
                if !self.command_map_binds_host("SELECT_MATCHING_UNITS") {
                    self.select_matching_units_hotkey();
                }
            }
            'w' if !ctrl && !alt => {
                // Retail CommandMap SELECT_ALL_AIRCRAFT KEY_W.
                if !self.command_map_binds_host("SELECT_ALL_AIRCRAFT") {
                    self.select_all_friendly_aircraft();
                }
            }
            'h' if !ctrl => {
                // Retail CommandMap VIEW_COMMAND_CENTER KEY_H.
                if !self.command_map_binds_host("VIEW_COMMAND_CENTER") {
                    self.issue_named_command_from_ui("Command_ViewCommandCenter");
                }
            }
            'h' if ctrl => {
                // Retail CommandMap SELECT_HERO Ctrl+H.
                if !self.command_map_binds_host("SELECT_HERO") {
                    self.select_hero_units_hotkey();
                }
            }
            'f' if ctrl => {
                // Retail CommandMap CREATE_FORMATION Ctrl+F.
                if !self.command_map_binds_host("CREATE_FORMATION") {
                    self.issue_named_command_from_ui("Command_CreateFormation");
                }
            }
            'b' if ctrl => {
                // Retail CommandMap PLACE_BEACON Ctrl+B.
                // C++ CommandXlat.cpp:3063-3080 arms the beacon GUI command
                // only in non-replay multiplayer games.
                if !self.command_map_binds_host("PLACE_BEACON")
                    && self.host_command_xlat_multiplayer_meta()
                {
                    self.issue_named_command_from_ui("Command_PlaceBeacon");
                }
            }
            'c' if ctrl => {
                // Retail CommandMap ALL_CHEER Ctrl+C.
                // C++ CommandXlat.cpp:3469-3477 cheers only in multiplayer.
                if !self.command_map_binds_host("ALL_CHEER") && self.host_is_in_multiplayer_game() {
                    self.issue_named_command_from_ui("Command_Cheer");
                }
            }
            'f' if !ctrl && !shift && !alt => {
                // Retail TOGGLE_FAST_FORWARD_REPLAY KEY_F.
                if !self.command_map_binds_host("TOGGLE_FAST_FORWARD_REPLAY") {
                    self.toggle_replay_fast_forward_hotkey();
                }
            }

            _ => return false,
        }
        true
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
        self.control.chat_panel.set_local_player_name(&name);
        self.control.chat_panel.set_target(target);
        let _ = self.control.chat_panel.open();
        if self.control.chat_panel.is_open() {
            // The editor can receive releases for gameplay keys held on entry.
            self.release_gameplay_keys();
        }
    }

    pub(super) fn route_key_to_chat_panel(&mut self, key: &Key) -> bool {
        use crate::ui::KeyCode;
        // Prefer UI key mapping then character text insert.
        if let Some(ui_key) = Self::to_ui_key_code(key) {
            if self.control.chat_panel.press_key(ui_key) {
                // Drain sent messages into HUD log.
                for ev in self.control.chat_panel.drain_events() {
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
            if self.control.chat_panel.type_text(s) {
                return true;
            }
        }
        false
    }

    /// Retail TOGGLE_CAMERA_TRACKING_DRAWABLE.
    /// C++ CommandXlat.cpp:3216-3218 only enables; off is auto-clear on empty
    /// selection (GameClient.cpp:587-597).
    pub(super) fn toggle_camera_tracking_drawable_hotkey(&mut self) {
        self.camera.tracking_selection = true;
        info!("Camera tracking selection enabled");
    }

    /// Retail TOGGLE_FAST_FORWARD_REPLAY (m_TiVOFastMode).
    /// C++ MetaEvent.cpp:473-489 — replay-only unless debug cheats; GUI:FF_ON/OFF.
    pub(super) fn toggle_replay_fast_forward_hotkey(&mut self) {
        if !self.presentation_or_boot_in_replay_game() {
            return;
        }
        self.replay.fast_forward = !self.replay.fast_forward;
        let key = if self.replay.fast_forward {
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
            logic.services.world_services.common(),
            &mut logic.view.display_options.show_behind_building_markers,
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
            if self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control)) {
                mods |= 1;
            }
            if self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt)) {
                mods |= 2;
            }
            if self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift)) {
                mods |= 4;
            }
            let usable = if shell {
                game_client::message_stream::meta_event::COMMAND_MAP_USABLE_SHELL
            } else {
                game_client::message_stream::meta_event::COMMAND_MAP_USABLE_GAME
            };
            game_client::message_stream::meta_event::lookup_receiving_command_map(
                self.control.game_client.meta_map(),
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
        if matches!(self.transition.current_state, GameState::Paused) {
            self.request_state_change(GameState::InGame);
            return Ok(true);
        }
        if self.pause.game_paused {
            // The host-only P pause can pause without entering GameState::Paused.
            // OPTIONS still owns resume in that legacy projection.
            self.host_set_paused(false);
            self.control.ui_manager
                .queue_event(UIEvent::ChangeScreen(Screen::GameHUD));
            return Ok(true);
        }
        if matches!(self.transition.current_state, GameState::InGame) {
            self.request_state_change(GameState::Paused);
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn dispatch_mapped_command(&mut self, name: &str) -> Result<bool, String> {
        #[cfg(feature = "game_client")]
        {
            let upper = name.to_ascii_uppercase();
            if let Some(held) = upper.strip_prefix("END_").and_then(HeldAction::from_name) {
                self.set_held_action(held, false);
                return Ok(true);
            }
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
                "DELETE_BEACON" if self.host_command_xlat_multiplayer_meta() => {
                    self.issue_named_command_from_ui("Command_RemoveBeacon");
                    true
                }
                // Offline Delete belongs to the production queue.
                "DELETE_BEACON" => false,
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
                        .view.session_view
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
                        && matches!(self.transition.current_state, GameState::InGame)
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
            let _ = name;
            Ok(false)
        }
    }

    /// Follow the first selected drawable (C++ GameClient.cpp:587-597).
    pub(super) fn update_camera_tracking_drawable(&mut self) {
        if !self.camera.tracking_selection {
            return;
        }
        // Selection via presentation-first ui_selected_ids.
        // C++ `getFirstSelectedDrawable()` is the first list entry, not centroid.
        let ids = self.ui_selected_ids(self.current_player_id);
        let Some(first) = ids.first().copied() else {
            self.camera.tracking_selection = false;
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
        let profile = self.application.gpui_menu.as_ref().and_then(|host| host.screenshot_directory());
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
        self.render.ww3d.lock().make_screenshot(&path);
        // C++ CommandXlat MSG_META_TAKE_SCREENSHOT only takeScreenShot().
        info!("screenshot queued to {}", path.display());
    }

    #[cfg(feature = "game_client")]
    pub(super) fn communicator_accepts_key(&self) -> bool {
        if self.transition.current_state != GameState::InGame
            || (self.game_logic.isInNetworkGame() && !self.control.control_bar.native_hud())
            || self.control.chat_panel.is_open()
            || self.control.control_bar.get_science_state().is_visible
            || self.control.game_client.quit_menu_visible()
        {
            return false;
        }
        self.control.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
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
        if self.control.control_bar.native_hud() || !self.game_logic.isInNetworkGame() {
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
        self.control.diplomacy_panel.toggle();
    }

    pub(super) fn sync_diplomacy_panel_from_world(&mut self) {
        use crate::ui::{DiplomacyPlayerEntry, DiplomacyPlayerStatus, DiplomacyRelation};
        let local_id = self.current_player_id as i32;
        self.control.diplomacy_panel.set_local_player_id(local_id);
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
        self.control.diplomacy_panel.set_players(rows);
        // Keep panel layout in sync with window.
        let (w, h) = super::types::logical_window_extent_for_mode(&self.application.window, self.host.headless);
        self.control.diplomacy_panel.resize(w, h);
    }

    /// Retail CAMERA_RESET (KEY_KP5).
    pub(super) fn reset_camera_view_hotkey(&mut self) {
        // C++ InGameUI.cpp:4139-4143 resetCamera at the *current* look-at.
        // Do not retarget the command center / team base.
        let stay = self.game_logic.view.session_view.target;
        self.reset_camera_pose_in_place();
        info!("CAMERA_RESET residual in-place -> {:?}", stay);
    }
}

/// Retail CommandMap SAVE_VIEW1..8 / VIEW_VIEW1..8 slot (0-based).
fn command_map_view_slot(prefix: &str, name: &str) -> Option<usize> {
    let rest = name.strip_prefix(prefix)?;
    let slot: usize = rest.parse().ok()?;
    (1..=8).contains(&slot).then(|| slot - 1)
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

#[cfg(test)]
mod tests;
