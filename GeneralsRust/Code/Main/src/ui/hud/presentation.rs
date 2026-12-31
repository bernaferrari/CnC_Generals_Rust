//! Presentation sync, localization/hotkey helpers, messages, and HUD state updates.

use super::*;

fn slugify_label(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('_') {
            slug.push('_');
        }
    }
    slug.trim_matches('_').to_string()
}

pub(crate) fn localized_entry(name: &str) -> String {
    let key = format!("hud.entry.{}", slugify_label(name));
    localization::localize(&key, name)
}

pub(crate) fn localized_command(name: &str) -> String {
    let key = format!("hud.command.{}", slugify_label(name));
    localization::localize(&key, name)
}

/// C++ `HotKeyManager::searchHotKey` (`HotKey.cpp:182-201`): first `&` marker.
pub(super) fn hotkey_char_from_ampersand(text: &str) -> Option<char> {
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            return chars.next();
        }
    }
    None
}

pub(super) fn keycode_from_hotkey_char(ch: char) -> Option<KeyCode> {
    match ch.to_ascii_uppercase() {
        'A' => Some(KeyCode::A),
        'B' => Some(KeyCode::B),
        'C' => Some(KeyCode::C),
        'D' => Some(KeyCode::D),
        'E' => Some(KeyCode::E),
        'F' => Some(KeyCode::F),
        'G' => Some(KeyCode::G),
        'H' => Some(KeyCode::H),
        'I' => Some(KeyCode::I),
        'J' => Some(KeyCode::J),
        'K' => Some(KeyCode::K),
        'L' => Some(KeyCode::L),
        'M' => Some(KeyCode::M),
        'N' => Some(KeyCode::N),
        'O' => Some(KeyCode::O),
        'P' => Some(KeyCode::P),
        'Q' => Some(KeyCode::Q),
        'R' => Some(KeyCode::R),
        'S' => Some(KeyCode::S),
        'T' => Some(KeyCode::T),
        'U' => Some(KeyCode::U),
        'V' => Some(KeyCode::V),
        'W' => Some(KeyCode::W),
        'X' => Some(KeyCode::X),
        'Y' => Some(KeyCode::Y),
        'Z' => Some(KeyCode::Z),
        '0' => Some(KeyCode::Key0),
        '1' => Some(KeyCode::Key1),
        '2' => Some(KeyCode::Key2),
        '3' => Some(KeyCode::Key3),
        '4' => Some(KeyCode::Key4),
        '5' => Some(KeyCode::Key5),
        '6' => Some(KeyCode::Key6),
        '7' => Some(KeyCode::Key7),
        '8' => Some(KeyCode::Key8),
        '9' => Some(KeyCode::Key9),
        _ => None,
    }
}

/// Live HUD hotkeys come from CommandButton TextLabel `&` markers, not a
/// hardcoded command-name table. C++ `ControlBar.cpp:2472-2476` calls
/// `TheHotKeyManager->searchHotKey(commandButton->getTextLabel())`.
fn command_button_hotkey(
    definitions: Option<&game_engine::common::ini::command_definitions::CommandDefinitions>,
    game_text: Option<&dyn super::super::GameTextLookup>,
    command_name: &str,
) -> Option<KeyCode> {
    let button = definitions?.find_command_button(command_name)?;
    let label = button.text_label.trim();
    if label.is_empty() {
        return None;
    }
    let (localized, exists) = game_text
        .map(|text| text.lookup(label))
        .unwrap_or_default();
    let source = if exists { localized.as_str() } else { label };
    hotkey_char_from_ampersand(source).and_then(keycode_from_hotkey_char)
}

/// C++ `UnicodeString::format`: substitute `%s`/`%d`/`%ls` in order.
fn format_game_text_args(template: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut args = args.iter();
    let mut rest = template;
    while let Some(index) = rest.find('%') {
        out.push_str(&rest[..index]);
        let tail = &rest[index..];
        let spec = ["%ls", "%s", "%d", "%i"].into_iter().find(|spec| tail.starts_with(spec));
        match (spec, spec.and_then(|_| args.next())) {
            (Some(spec), Some(arg)) => {
                out.push_str(arg);
                rest = &tail[spec.len()..];
            }
            _ => {
                out.push('%');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

impl GameHUD {
    /// Bind the owning engine's GameClient text catalog.
    #[cfg(feature = "game_client")]
    pub(crate) fn admit_game_text(&mut self, text: std::sync::Arc<std::sync::RwLock<game_client::game_text::GameText>>) {
        self.game_text = Some(text);
    }

    /// Apply presentation ControlBar unit-command (Command_* names).
    pub fn apply_presentation_unit_commands(&mut self, commands: &[crate::ui::UnitCommandButton]) {
        self.apply_presentation_unit_commands_with(None, commands);
    }

    /// Same, with the receiving instance's CommandButton catalog for TextLabel
    /// hotkeys (C++ ControlBar.cpp:2472-2476 reads that engine's buttons).
    pub fn apply_presentation_unit_commands_with(
        &mut self,
        definitions: Option<&game_engine::common::ini::command_definitions::CommandDefinitions>,
        commands: &[crate::ui::UnitCommandButton],
    ) {
        let button_size = 48u32;
        let spacing = 4u32;
        // Wrap at 7 buttons per row inside the authored 140px command bar
        // (14 ButtonCommand slots = two rows); a single row overflows
        // 800-wide windows (C++ ControlBar.cpp:2177-2188).
        let start_x = (self.screen_size.0 / 2) as i32 - 200;
        let start_y = self.screen_size.1 as i32 - layout::CONTROL_BAR_HEIGHT as i32;
        let row_pitch = (button_size + spacing) as i32;
        // apply_to_game_hud re-applies the last presentation freeze every
        // render frame; clear+rebuild reset per-button hover state each frame
        // (hover/flash flicker on the command strip). Diff the derived
        // projection and rebuild only when the command list changed.
        let unchanged = commands.len() == self.command_buttons.len()
            && commands
                .iter()
                .zip(self.command_buttons.iter())
                .enumerate()
                .all(|(i, (cmd, btn))| {
                    btn.command == cmd.command_name
                        && btn.position
                            == (
                                start_x + (i % layout::COMMAND_BUTTONS_PER_ROW) as i32 * row_pitch,
                                start_y + (i / layout::COMMAND_BUTTONS_PER_ROW) as i32 * row_pitch,
                            )
                        && btn.size == (button_size, button_size)
                        && btn.icon.as_str()
                            == if cmd.button_image.is_empty() {
                                cmd.command_name.as_str()
                            } else {
                                cmd.button_image.as_str()
                            }
                        && btn.enabled == (cmd.enabled && !cmd.command_name.is_empty())
                        && btn.not_ready
                            == (cmd.availability == crate::ui::UnitCommandAvailability::NotReady)
                        && btn.active
                            == (cmd.availability == crate::ui::UnitCommandAvailability::Active)
                        && btn.button_image == cmd.button_image
                        && btn.overlay_image == cmd.overlay_image
                        && btn.exit_object_id == cmd.exit_object_id
                });
        if unchanged {
            return;
        }
        self.command_buttons.clear();
        let game_text = self.game_text.clone();
        for (i, cmd) in commands.iter().enumerate() {
            let hotkey = if cmd.command_name.is_empty() {
                None
            } else {
                command_button_hotkey(definitions, game_text.as_deref(), &cmd.command_name)
            };
            let icon = if !cmd.button_image.is_empty() {
                cmd.button_image.clone()
            } else {
                cmd.command_name.clone()
            };
            self.command_buttons.push(CommandButton {
                command: cmd.command_name.clone(),
                position: (
                    start_x + (i % layout::COMMAND_BUTTONS_PER_ROW) as i32 * row_pitch,
                    start_y + (i / layout::COMMAND_BUTTONS_PER_ROW) as i32 * row_pitch,
                ),
                size: (button_size, button_size),
                icon,
                hotkey,
                enabled: cmd.enabled && !cmd.command_name.is_empty(),
                hovered: false,
                not_ready: cmd.availability == crate::ui::UnitCommandAvailability::NotReady,
                active: cmd.availability == crate::ui::UnitCommandAvailability::Active,
                button_image: cmd.button_image.clone(),
                overlay_image: cmd.overlay_image.clone(),
                exit_object_id: cmd.exit_object_id,
            });
        }
    }

    pub fn apply_presentation_superweapon_timers(
        &mut self,
        timers: &[crate::ui::hud_state::UiSuperweaponTimer],
    ) {
        self.presentation_superweapon_timers = timers
            .iter()
            .filter(|t| t.unlocked)
            .map(|t| PresentationSwTimer {
                name: t.name.clone(),
                template_name: t.template_name.clone(),
                remaining: t.remaining,
                recharge_time: t.recharge_time,
                ready: t.ready,
                unlocked: t.unlocked,
            })
            .collect();
    }

    pub fn presentation_superweapon_timers(&self) -> &[PresentationSwTimer] {
        &self.presentation_superweapon_timers
    }

    /// Replace local build-queue residual with presentation production items
    /// for the primary selected producer (C++ ControlBar queue strip).
    pub fn sync_production_queue_from_presentation(
        &mut self,
        items: &[crate::presentation_frame::PresentationProductionItem],
    ) {
        self.construction_panel.building_queue.clear();
        for (idx, item) in items.iter().enumerate() {
            let progress = item.progress_ratio.clamp(0.0, 1.0);
            let build_time = item.total_time.max(0.01);
            let remaining = build_time * (1.0 - progress);
            self.construction_panel.building_queue.push(BuildQueueItem {
                item_name: item.template_name.clone(),
                display_name: localized_entry(&item.template_name),
                progress,
                cost: item.cost_supplies as i32,
                build_time,
                remaining_time: remaining,
                production_id: idx as u32,
                queue_index: idx,
                position: (0, 0),
                size: (0, 0),
                is_upgrade: item.is_upgrade,
            });
        }
        self.construction_panel.layout_queue_slots();
    }

    pub fn apply_can_make_cameos(&mut self, cameos: &[crate::ui::CanMakeCameoUi]) {
        if cameos.is_empty() {
            return;
        }
        let lookup: std::collections::HashMap<String, bool> = cameos
            .iter()
            .map(|c| (c.template_name.to_ascii_lowercase(), c.available))
            .collect();
        self.construction_panel.apply_can_make_availability(&lookup);
    }

    /// Create new game HUD
    pub fn new() -> Self {
        let screen_size = (1024, 768);
        let (minimap_w, minimap_h) = minimap_size(screen_size.0, screen_size.1);
        let (minimap_x, minimap_y) = minimap_position(screen_size.0, screen_size.1);

        Self {
            game_text: None,
            resource_display: ResourceDisplay::new(10, 10),
            minimap: MiniMap::new(minimap_x, minimap_y, minimap_w, minimap_h),
            construction_panel: ConstructionPanel::new(
                10,
                screen_size.1 as i32 - layout::HUD_PANEL_HEIGHT as i32,
            ),
            minimap_panel: MinimapUIState::default(),
            selected_units: Vec::new(),
            selection_panel: ControlBarSelectionPanelState::default(),
            screen_size,
            visible: true,
            command_buttons: Vec::new(),
            pending_ui_events: Vec::new(),
            pending_gui_sounds: Vec::new(),
            presentation_superweapon_timers: Vec::new(),
            show_selection_health: true,
            messages: Vec::new(),
            beacon_markers: Vec::new(),
            beacon_events: Vec::new(),
            game_time: Duration::from_secs(0),
            next_script_message: 0,
            next_radar_message: 0,
            applied_presentation_event_frame: None,
            presentation_world_epoch: None,
        }
    }

    /// Drain hotkey-raised UI events for the engine command path.
    pub fn drain_pending_ui_events(&mut self) -> Vec<crate::ui::UIEvent> {
        std::mem::take(&mut self.pending_ui_events)
    }

    pub fn initialize(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // C++ InGameUI::init has no "game started" overlay toast.
        Ok(())
    }

    /// Update HUD
    pub fn update(&mut self, delta_time: f32) -> Result<(), Box<dyn std::error::Error>> {
        let delta_time = if delta_time.is_finite() && delta_time > 0.0 {
            delta_time
        } else {
            0.0
        };

        self.resource_display.update(delta_time);

        // Production queue clocks come from ProductionUpdate via presentation.
        // Do not locally decrement remaining_time or invent complete toasts.

        // Update game time
        self.game_time += Duration::from_secs_f32(delta_time);

        // Clean old messages (keep 30 seconds of history)
        let current_time = self.game_time.as_secs_f32();
        self.messages
            .retain(|msg| current_time - msg.spawn_time <= 30.0);

        Ok(())
    }

    /// Quiet presentation-driven selection sync (no toast spam each frame).
    ///
    /// Production path: `PresentationFrame::apply_to_game_hud` overwrites IDs +
    /// health/name identity from the immutable snapshot after each logic step
    /// (and after map load / skirmish start seed). Also refreshes the ControlBar
    /// selection panel (health strip) from the same snapshot-owned infos.
    pub fn sync_selection_from_presentation(
        &mut self,
        unit_ids: Vec<ObjectId>,
        mut unit_infos: crate::ui::hud_state::SelectionRows,
    ) {
        let selection_changed = self.selected_units != unit_ids;
        self.selected_units = unit_ids;
        if !self.show_selection_health {
            // Options residual: hide health numbers/bars on selection strip.
            for info in std::sync::Arc::make_mut(&mut unit_infos) {
                info.health_current = 0.0;
                info.health_maximum = 0.0;
            }
        }
        self.selection_panel = ControlBarSelectionPanelState::from_unit_infos(unit_infos);
        if selection_changed {
            self.update_command_buttons();
            // Prefer presentation producer residual for construction panel.
            // Hide when selection is empty or primary is not a producer (C++ ControlBar).
            let producer = self
                .selection_panel
                .unit_infos
                .iter()
                .find(|info| info.can_produce);
            if let Some(info) = producer {
                let override_cs = if info.command_set_override.is_empty() {
                    None
                } else {
                    Some(info.command_set_override.as_str())
                };
                self.construction_panel
                    .show_for_building_with_command_set(&info.name, override_cs);
            } else if self
                .construction_panel
                .pending_structure_placement
                .is_none()
            {
                // Keep panel if structure placement is armed (cameo → map click).
                self.construction_panel.hide();
            }
        }
    }

    /// Selected object IDs currently shown on the HUD command strip.
    pub fn selected_unit_ids(&self) -> &[ObjectId] {
        &self.selected_units
    }

    /// Selected unit identity (health/name) from presentation when available.
    pub fn selected_unit_infos(&self) -> &[UnitDisplayInfo] {
        &self.selection_panel.unit_infos
    }

    /// ControlBar/WND selection panel state (health/name) from presentation.
    pub fn selection_panel(&self) -> &ControlBarSelectionPanelState {
        &self.selection_panel
    }

    /// Update resources
    pub fn update_resources(&mut self, credits: i32, power: i32, max_power: i32) {
        self.resource_display
            .update_resources(credits, power, max_power);

        if self.construction_panel.visible {
            for button in &mut self.construction_panel.construction_buttons {
                button.enabled = credits >= button.cost;
            }
        }

        // C++ low power is EVA + PowerWindow fill, not an InGameUI message.
    }

    /// Update minimap
    pub fn update_minimap(
        &mut self,
        units: impl IntoIterator<Item = impl Borrow<(ObjectId, f32, f32, u8)>>,
    ) {
        self.minimap.update_units(units);
    }

    /// Update radar ping overlays on the minimap (world coordinates)
    pub fn update_radar_pings(
        &mut self,
        pings: &[crate::ui::RadarPing],
        world_min: Vec3,
        world_max: Vec3,
    ) {
        self.minimap_panel.world_min = world_min;
        self.minimap_panel.world_max = world_max;
        self.minimap_panel.radar_pings.clear();
        self.minimap_panel.radar_pings.extend_from_slice(pings);
        // Clear beacon highlight when new radar overlays are applied to avoid stale glow.
        self.minimap_panel.beacon_highlight = None;
    }

    /// Add message to log
    pub fn add_message(&mut self, text: &str, message_type: MessageType) {
        self.messages.push(GameMessage {
            text: text.to_string(),
            spawn_time: self.game_time.as_secs_f32(),
            message_type,
            position: None,
            radar_kind: RadarPingKind::Generic,
        });

        // Keep only last 10 messages visible
        if self.messages.len() > 10 {
            self.messages.remove(0);
        }
    }

    /// Convenience helper for generic info text
    /// Test/honesty: number of active HUD messages.
    pub fn message_count_for_test(&self) -> usize {
        self.messages.len()
    }

    /// Reset the frame dedup key when a new host world reuses logic-frame IDs.
    pub fn prepare_presentation_world(&mut self, world_epoch: u64) {
        if self.presentation_world_epoch != Some(world_epoch) {
            self.presentation_world_epoch = Some(world_epoch);
            self.next_script_message = 0;
            self.next_radar_message = 0;
            self.applied_presentation_event_frame = None;
        }
    }

    /// A query may have displayed a prefix before publication. A newly attached
    /// HUD can also start partway through a match, without seeing earlier batches.
    pub(crate) fn apply_script_messages(&mut self, end: u64, messages: &[String]) {
        if end <= self.next_script_message {
            return;
        }
        let unread = (end - self.next_script_message).min(messages.len() as u64) as usize;
        for message in &messages[messages.len() - unread..] {
            self.push_script_message(message);
        }
        self.next_script_message = end;
    }

    /// Number of unseen entries at the tail of this batch. A query and its
    /// publication can overlap, and a worker can join multiple batches.
    pub(crate) fn unread_radar_messages(&mut self, end: u64) -> u64 {
        let unread = end.saturating_sub(self.next_radar_message);
        self.next_radar_message = self.next_radar_message.max(end);
        unread
    }

    /// True when this HUD has not yet applied `logic_frame`'s frozen radar events.
    pub fn begin_presentation_event_apply(&mut self, logic_frame: u32) -> bool {
        if self.applied_presentation_event_frame == Some(logic_frame) {
            return false;
        }
        self.applied_presentation_event_frame = Some(logic_frame);
        true
    }

    pub fn push_info_message(&mut self, text: &str) {
        self.add_message(text, MessageType::Info);
    }

    /// Push a radar/beacon event with optional world position and kind for display/focus.
    /// Translate a label through the owning client's catalog (labels carry a
    /// `:`); with no catalog bound the label itself is shown.
    fn translate_label(&self, label: &str) -> String {
        match self.game_text.as_deref() {
            Some(game_text) => crate::assets::ini_parser::display_label_text(label, |key| {
                game_text.lookup(key).0
            }),
            None => label.to_string(),
        }
    }

    fn format_label_message(
        &self,
        label: &str,
        args: &[generals_presentation::events::TextArg],
    ) -> String {
        use generals_presentation::events::TextArg;
        let args: Vec<String> = args
            .iter()
            .map(|arg| match arg {
                TextArg::Literal(text) => text.clone(),
                TextArg::Label(label) => self.translate_label(label),
                TextArg::Format(label, args) => self.format_label_message(label, args),
            })
            .collect();
        format_game_text_args(&self.translate_label(label), &args)
    }

    pub fn add_radar_message(&mut self, text: &str, position: Option<Vec3>, kind: RadarPingKind) {
        self.add_radar_label(text, &[], position, kind);
    }

    /// C++ `TheInGameUI->message(TheGameText->fetch(label).format(args))`
    /// against this HUD's owning client catalog; plain text is shown as is.
    pub fn add_radar_label(
        &mut self,
        label: &str,
        args: &[generals_presentation::events::TextArg],
        position: Option<Vec3>,
        kind: RadarPingKind,
    ) {
        let text = self.format_label_message(label, args);
        let entry = GameMessage {
            text,
            spawn_time: self.game_time.as_secs_f32(),
            message_type: MessageType::Radar,
            position,
            radar_kind: kind,
        };
        self.messages.push(entry.clone());
        self.beacon_events.push(entry);

        if self.messages.len() > 10 {
            self.messages.remove(0);
        }
        if self.beacon_events.len() > 10 {
            self.beacon_events.remove(0);
        }
    }

    pub fn push_script_message(&mut self, text: &str) {
        let localized = localization::localize_with_args(
            "hud.script.message_logged",
            "{message}",
            &[("message", text)],
        );
        self.add_message(&localized, MessageType::Script);
    }

    /// Resize HUD
    pub fn resize(&mut self, width: u32, height: u32) {
        self.screen_size = (width, height);

        // Reposition components — authored LeftHUD bottom-left rect.
        let (minimap_w, minimap_h) = minimap_size(width, height);
        let (minimap_x, minimap_y) = minimap_position(width, height);
        self.minimap.position = (minimap_x, minimap_y);
        self.minimap.set_size(minimap_w, minimap_h);
        self.minimap_panel
            .set_screen_pos(minimap_x as f32, minimap_y as f32);
        self.minimap_panel.width = minimap_w as f32;
        self.minimap_panel.height = minimap_h as f32;

        self.construction_panel.position = (10, height as i32 - layout::HUD_PANEL_HEIGHT as i32);
    }

    /// Toggle HUD visibility
    pub fn toggle_visibility(&mut self) {
        self.visible = !self.visible;
    }

    pub fn set_show_selection_health(&mut self, enabled: bool) {
        self.show_selection_health = enabled;
    }

    pub fn show_selection_health(&self) -> bool {
        self.show_selection_health
    }

    /// Control-bar / HUD strip visibility.
    pub fn hud_visible(&self) -> bool {
        self.visible
    }

    // Private methods

    fn update_command_buttons(&mut self) {
        self.command_buttons.clear();

        if self.selected_units.is_empty() {
            return;
        }
        // Same 7-per-row wrap inside the authored command bar as the
        // presentation strip above.
        let button_size = 48u32;
        let spacing = 4u32;
        let start_x = (self.screen_size.0 / 2) as i32 - 200;
        let start_y = self.screen_size.1 as i32 - layout::CONTROL_BAR_HEIGHT as i32;
        let row_pitch = (button_size + spacing) as i32;

        let commands = [
            ("Move", "move_icon", Some(KeyCode::M)),
            ("Attack", "attack_icon", Some(KeyCode::A)),
            ("Stop", "stop_icon", Some(KeyCode::S)),
            ("Guard", "guard_icon", Some(KeyCode::G)),
        ];
        for (i, (command, icon, hotkey)) in commands.iter().enumerate() {
            self.command_buttons.push(CommandButton {
                command: command.to_string(),
                position: (
                    start_x + (i % layout::COMMAND_BUTTONS_PER_ROW) as i32 * row_pitch,
                    start_y + (i / layout::COMMAND_BUTTONS_PER_ROW) as i32 * row_pitch,
                ),
                size: (button_size, button_size),
                icon: icon.to_string(),
                hotkey: *hotkey,
                enabled: true,
                hovered: false,
                not_ready: false,
                active: false,
                button_image: String::new(),
                overlay_image: None,
                exit_object_id: None,
            });
        }
    }

    pub(super) fn format_game_time(&self) -> String {
        let total_seconds = self.game_time.as_secs();
        let minutes = total_seconds / 60;
        let seconds = total_seconds % 60;
        format!("{:02}:{:02}", minutes, seconds)
    }
}
