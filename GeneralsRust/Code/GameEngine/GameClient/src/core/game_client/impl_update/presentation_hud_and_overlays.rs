// Included by `game_client/impl_update.rs`: letterbox/cinematic overlays, HUD/message/superweapon bridges, unit catalog, and mouseover hints.

impl GameClient {
    /// Apply presentation cinematic letterbox residual to GraphicsDisplay.
    ///
    /// C++ script camera letterbox residual without dual-owning Main RenderPipeline 3D draw.
    pub fn apply_presentation_cinematic_letterbox(&mut self, enabled: bool) {
        self.script_display.fx_mut().set_letterbox_enabled(enabled);
    }

    /// C++ `W3DDisplay::renderLetterBox` fade (LETTER_BOX_FADE_TIME = 1000 ms).
    pub fn letterbox_overlay_fade(&self) -> f32 {
        const LETTER_BOX_FADE_TIME_MS: f32 = 1000.0;
        let Some(start) = self.script_display.fx().letterbox_fade_start_time else {
            return if self.script_display.fx().letterbox_enabled() {
                1.0
            } else {
                0.0
            };
        };
        let t = (start.elapsed().as_millis() as f32 / LETTER_BOX_FADE_TIME_MS).clamp(0.0, 1.0);
        if self.script_display.fx().letterbox_enabled() {
            t
        } else {
            1.0 - t
        }
    }

    /// Whether letterbox bars should be drawn (enabled or still fading out).
    pub fn letterbox_overlay_visible(&self) -> bool {
        self.letterbox_overlay_fade() > 0.0
    }

    pub fn letterbox_overlay_enabled(&self) -> bool {
        self.script_display.fx().letterbox_enabled()
    }

    /// C++ W3DDisplay::draw movie blit + copyright + letterbox on the live present path.
    pub fn queue_host_display_overlays(&mut self, width: f32, height: f32) {
        let fade = self.letterbox_overlay_fade();
        let enabled = self.letterbox_overlay_enabled();
        let (display, renderer) = self.split_script_display_and_ui_renderer();
        if let Some(renderer) = renderer {
            display.fx_mut().present_host_overlays(
                renderer,
                width.max(1.0) as u32,
                height.max(1.0) as u32,
                fade,
                enabled,
            );
        }
    }

    /// Apply presentation military caption residual to InGameUI subsystem.
    ///
    /// C++ military subtitle residual; duration from presentation freeze.
    pub fn apply_presentation_military_caption(
        &mut self,
        caption: Option<&str>,
        remaining_ms: Option<i32>,
        frame: u32,
    ) {
        let text = caption.filter(|t| !t.is_empty());
        let incoming_ms = remaining_ms.unwrap_or(-1);
        // Presentation freezes each frame. C++ militarySubtitle always
        // remove+recreate. Re-arm when leftover remaining_ms jumps up
        // for the same string (scripts_camera re-fire).
        if self.last_applied_military_caption.as_deref() == text {
            if incoming_ms
                > self
                    .last_applied_military_caption_remaining_ms
                    .unwrap_or(-1)
            {
                if let Some(text) = text {
                    self.push_presentation_military_caption(text, remaining_ms, frame);
                }
            }
            self.last_applied_military_caption_remaining_ms = remaining_ms;
            return;
        }
        self.last_applied_military_caption = text.map(|t| t.to_string());
        self.last_applied_military_caption_remaining_ms = remaining_ms;
        let Some(text) = text else {
            // C++ removeMilitarySubtitle deletes the subtitle — nothing remains.
            if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                {
                    let ui = ui;
                    ui.clear_military_subtitles();
                }
            }
            return;
        };
        self.push_presentation_military_caption(text, remaining_ms, frame);
    }

    fn push_presentation_military_caption(
        &mut self,
        text: &str,
        remaining_ms: Option<i32>,
        frame: u32,
    ) {
        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return;
        };
        let ui = ui;
        let ms = remaining_ms.unwrap_or(10_000).max(0);
        self.window_manager_owner.with_manager(|manager| {
            crate::gui::callbacks::diplomacy::update_diplomacy_briefing_text(
                text,
                false,
                manager,
                self.menu_manager.diplomacy_mut(),
            );
            ui.push_military_subtitle(text, ms, frame, manager);
        });
    }

    /// Wave 1060: presentation floating cash/text residual → InGameUI subsystem residual.
    pub fn apply_presentation_floating_texts(
        &mut self,
        entries: &[(String, [f32; 3], (u8, u8, u8, u8), u32, u32)],
    ) {
        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return;
        };
        ui.replace_floating_texts_from_presentation(entries);
    }

    /// Presentation MoneyPickUp / world Anim2D residual → InGameUI postDraw.
    pub fn apply_presentation_world_anims(
        &mut self,
        host_epoch: u64,
        logic_frame: u32,
        game_paused: bool,
        entries: &[game_engine::common::world_animation::WorldAnimationPresentation],
    ) {
        self.owned_world_animations
            .observe_owner(host_epoch, logic_frame, game_paused, entries);
        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return;
        };
        ui.replace_world_anims_from_presentation(entries);
    }

    /// Presentation PublicTimer residual → InGameUI postDraw countdown strip.
    pub fn apply_presentation_superweapon_timers(&mut self, timers: &[(String, String, bool)]) {
        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return;
        };
        let existing = ui.presentation_superweapon_timers();
        if timers.len() == existing.len()
            && timers.iter().zip(existing).all(|((name, countdown, ready), current)| {
                current.name == *name
                    && current.countdown_text == *countdown
                    && current.ready == *ready
            })
        {
            return;
        }
        let packed: Vec<crate::core::subsystems::PresentationSuperweaponTimerResidual> = timers
            .iter()
            .map(|(name, countdown_text, ready)| {
                crate::core::subsystems::PresentationSuperweaponTimerResidual {
                    name: name.clone(),
                    countdown_text: countdown_text.clone(),
                    ready: *ready,
                }
            })
            .collect();
        ui.replace_superweapon_timers_from_presentation(&packed);
    }

    /// Host injection point for the InGameUI subsystem (creation order is
    /// host-owned; tests install a default subsystem to observe the HUD).
    /// Drain inbound network chat lines from the frame bridge into the
    /// in-game chat history / disconnect screen and HUD message area
    /// (C++ ConnectionManager.cpp:599-653).
    pub fn drain_network_bridge_chat(&mut self, logic_frame: u32) {
        #[cfg(feature = "network")]
        {
            let Some(bridge) = self.network_bridge.as_ref() else {
                return;
            };
            let incoming = bridge.take_incoming_chat();
            if incoming.is_empty() {
                return;
            }
            let local_slot = game_network::get_network()
                .map(|net| net.local_player_id())
                .unwrap_or(0);
            for item in incoming {
                let sender_name = format!("P{}", item.sender_id);
                let line = self
                    .menu_manager
                    .ingame_ui_mut()
                    .chat_mut()
                    .receive_network_message_filtered(
                        item.sender_id,
                        &sender_name,
                        item.message,
                        item.target_mask,
                        item.is_disconnect,
                        local_slot,
                        false,
                        false,
                        false,
                    );
                if let Some(display) = line {
                    if !item.is_disconnect {
                        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                            ui.push_hud_message_at(display, logic_frame);
                        }
                    }
                }
            }
        }
        #[cfg(not(feature = "network"))]
        let _ = logic_frame;
    }

    pub fn set_in_game_ui_subsystem(&mut self, ui: crate::core::subsystems::InGameUISubsystem) {
        let mut ui = ui;
        if self.input_authority == ClientInputAuthority::NativeHosted {
            ui.admit_native_control_bar_transport();
        }
        let mut ui = ui;
        ui.set_local_player_id(self.local_player_id);
        ui.admit_game_text(self.ensure_game_text_store());
        self.subsystem_manager.in_game_ui = Some(ui);
    }

    /// Borrow the already installed receiving mouse service; never selects the singleton.
    pub fn input_mouse(&self) -> Option<&crate::input::Mouse> {
        self.subsystem_manager.input_mouse.as_ref()
    }
    pub fn input_mouse_mut(&mut self) -> Option<&mut crate::input::Mouse> {
        self.subsystem_manager.input_mouse.as_mut()
    }

    /// Borrow this client's installed UI; no published or cloned mutable owner.
    pub fn in_game_ui_subsystem(&self) -> Option<&crate::core::subsystems::InGameUISubsystem> {
        self.subsystem_manager.in_game_ui.as_ref()
    }
    pub fn in_game_ui_subsystem_mut(
        &mut self,
    ) -> Option<&mut crate::core::subsystems::InGameUISubsystem> {
        self.subsystem_manager.in_game_ui.as_mut()
    }

    /// C++ InGameUI::addSuperweapon bridge (InGameUI.cpp:548-580): drain
    /// GameLogic's TheInGameUI::add_superweapon store into the live client
    /// superweapon strip, tick the countdown, and bridge the visible draw
    /// entries into the presentation residual impl_draw renders each HUD
    /// build. Runs from the client frame tick (dual-world and presentation
    /// shell paths); C++ is same-process so this store did not exist there.
    pub fn sync_superweapon_strip_from_logic(&mut self) {
        if self.input_authority == ClientInputAuthority::NativeHosted {
            return;
        }
        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return;
        };
        let entries =
            gamelogic::helpers::TheInGameUI::superweapon_entries(ui.logic_world().as_deref());
        let guard = ui;
        crate::gui::ingame_ui::live_superweapon_strip_sync(
            &mut guard.superweapon_strip,
            &entries,
            self.frame,
            &mut guard.eva,
        );
        let packed: Vec<crate::core::subsystems::PresentationSuperweaponTimerResidual> =
            crate::gui::ingame_ui::live_superweapon_draw_entries(&mut guard.superweapon_strip)
                .into_iter()
                .map(|(name, countdown_text, ready)| {
                    crate::core::subsystems::PresentationSuperweaponTimerResidual {
                        name,
                        countdown_text,
                        ready,
                    }
                })
                .collect();
        guard.replace_superweapon_timers_from_presentation(&packed);
    }

    /// Display a message through this client's HUD with its logic frame.
    pub fn push_hud_message_at(&mut self, message: String, frame: u32) -> bool {
        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return false;
        };
        let ui = ui;
        ui.push_hud_message_at(message, frame);
        true
    }

    /// C++ `TheInGameUI->message` HUD bridge: drain GameLogic's displayed
    /// message store into the drawn InGameUI-subsystem HUD messages with
    /// GameText localization (VictoryConditions.cpp:174-176 pushes
    /// `GUI:PlayerHasBeenDefeated` + player name; radar messages push
    /// `RADAR:*` labels). The first local defeat also forces the radar on
    /// and switches in-game chat to Everyone (VictoryConditions.cpp:200-215).
    pub fn drain_logic_hud_messages(&mut self, logic_frame: u32) {
        if self.input_authority == ClientInputAuthority::NativeHosted {
            return;
        }
        let world = self
            .subsystem_manager
            .in_game_ui
            .as_ref()
            .and_then(|ui| ui.logic_world());
        let messages = gamelogic::helpers::TheInGameUI::drain_displayed_messages(world.as_deref());
        if messages.is_empty() {
            return;
        }
        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return;
        };
        let guard = ui;
        for message in messages {
            let (display, defeat) = Self::localize_logic_hud_message(&message);
            guard.push_hud_message_at(display, logic_frame);
            if defeat && gamelogic::helpers::TheVictoryConditions::is_local_defeat() {
                // C++ VictoryConditions.cpp:212-213 (one-shot latch on the
                // local player's elimination).
                if let Ok(mut radar) =
                    game_engine::common::system::radar::get_radar_system().write()
                {
                    radar.force_on(true);
                }
                let label = self.menu_manager.ingame_ui_mut().assign_chat_type(
                    crate::gui::callbacks::ingame_callbacks::InGameChatType::Everyone,
                );
                if let Some(label) = label {
                    let _ = label.borrow_mut().set_text(
                        &crate::gui::callbacks::ingame_callbacks::chat_type_label(
                            &crate::gui::callbacks::ingame_callbacks::InGameChatType::Everyone,
                            false,
                        ),
                    );
                }
            }
        }
    }

    /// Localize one GameLogic HUD message the way C++ `InGameUI::message`
    /// does: the label is a GameText key; `GUI:PlayerHasBeenDefeated {name}`
    /// substitutes the player name into the localized template. Returns the
    /// display text and whether this is a defeat announcement.
    fn localize_logic_hud_message(message: &str) -> (String, bool) {
        const DEFEAT_LABEL: &str = "GUI:PlayerHasBeenDefeated";
        if message == DEFEAT_LABEL {
            return Self::localize_defeat_message("");
        }
        if let Some(rest) = message.strip_prefix(DEFEAT_LABEL) {
            if rest.starts_with(' ') {
                return Self::localize_defeat_message(rest.trim_start());
            }
        }
        // Plain label-style strings ("RADAR:UnderAttack") localize through
        // the same GameText seam the rest of the HUD uses; anything the
        // string table does not know is displayed verbatim.
        if message.contains(':') {
            let (text, exists) = crate::game_text::GameText::fetch_with_exists(message);
            if exists {
                return (text, false);
            }
        }
        (message.to_string(), false)
    }

    fn localize_defeat_message(name: &str) -> (String, bool) {
        let template = crate::game_text::GameText::fetch("GUI:PlayerHasBeenDefeated");
        if template.starts_with("MISSING:") {
            return (format!("{name} has been defeated"), true);
        }
        (template.replace("%s", name), true)
    }

    /// Apply presentation cinematic text as a W3DDisplay caption residual.
    ///
    /// C++ `doDisplayCinematicText` → `setCinematicText` / `setCinematicFont` /
    /// `setCinematicTextFrames(LOGICFRAMES_PER_SECOND * time)`. Drawn centered
    /// at 90% screen height over the letterbox; not an InGameUI HUD message.
    pub fn apply_presentation_cinematic_text(
        &mut self,
        text: Option<&str>,
        remaining_ms: Option<i32>,
        font: Option<&str>,
    ) {
        let text = text.filter(|t| !t.is_empty());
        let incoming_ms = remaining_ms.unwrap_or(-1);
        if self.last_applied_cinematic_text.as_deref() == text {
            // C++ resets frames on every fire. Leftover remaining_ms jumps up
            // only when DISPLAY_CINEMATIC_TEXT re-arms the same string.
            if incoming_ms > self.last_applied_cinematic_remaining_ms.unwrap_or(-1) {
                self.arm_cinematic_overlay(remaining_ms, font);
            } else if let Some(font) = font.filter(|f| !f.is_empty()) {
                if self.cinematic_overlay_font.as_deref() != Some(font) {
                    self.cinematic_overlay_font = Some(font.to_string());
                }
            }
            self.last_applied_cinematic_remaining_ms = remaining_ms;
            return;
        }
        self.last_applied_cinematic_text = text.map(|t| t.to_string());
        self.last_applied_cinematic_remaining_ms = remaining_ms;
        let Some(_) = text else {
            self.cinematic_overlay_font = None;
            self.cinematic_overlay_frames = 0;
            return;
        };
        self.arm_cinematic_overlay(remaining_ms, font);
    }

    fn arm_cinematic_overlay(&mut self, remaining_ms: Option<i32>, font: Option<&str>) {
        self.cinematic_overlay_font = font.filter(|f| !f.is_empty()).map(|f| f.to_string());
        // C++ frames = LOGICFRAMES_PER_SECOND * time; remaining_ms is the
        // live residual of that countdown.
        const LOGICFRAMES_PER_SECOND: u32 = 30;
        self.cinematic_overlay_frames = remaining_ms
            .map(|ms| ((ms.max(0) as u32) * LOGICFRAMES_PER_SECOND + 999) / 1000)
            .filter(|frames| *frames > 0)
            .unwrap_or(LOGICFRAMES_PER_SECOND * 10);
    }

    /// C++ `ScriptActions::doDisplayCinematicText` fontType parse.
    /// WorldBuilder: `"Name - Size:N"` / `"Name - Size:N [Bold]"`.
    /// GUIEdit: `"Name - Size: N [Bold]"`.
    pub fn parse_cinematic_font_type(font_type: &str) -> (String, i32, bool) {
        let bold = font_type.ends_with("[Bold]");
        let size = font_type
            .rsplit_once("Size:")
            .and_then(|(_, rest)| {
                let digits: String = rest
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                digits.parse().ok()
            })
            .unwrap_or(0);
        let name = font_type
            .split_once(" - ")
            .map(|(name, _)| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| {
                font_type
                    .split(|c: char| c == ' ' || c == '-')
                    .next()
                    .unwrap_or(font_type)
                    .to_string()
            });
        (name, size, bold)
    }

    /// C++ `adjustFontSize` of the parsed FONT_NAME point size.
    pub fn cinematic_caption_point_size(font_type: Option<&str>) -> i32 {
        let parsed = font_type
            .map(Self::parse_cinematic_font_type)
            .map(|(_, size, _)| size)
            .filter(|&size| size > 0)
            .unwrap_or(12);
        crate::global_language::get_global_language_data()
            .read()
            .map(|data| data.adjust_font_size(parsed))
            .unwrap_or(parsed)
    }

    /// Live cinematic caption (text, optional font, remaining rendered frames).
    pub fn cinematic_overlay(&self) -> Option<(&str, Option<&str>, u32)> {
        let text = self.last_applied_cinematic_text.as_deref()?;
        if self.cinematic_overlay_frames == 0 {
            return None;
        }
        Some((
            text,
            self.cinematic_overlay_font.as_deref(),
            self.cinematic_overlay_frames,
        ))
    }

    /// C++ `m_cinematicTextFrames--` once per rendered frame.
    pub fn decrement_cinematic_overlay_frame(&mut self) {
        if self.cinematic_overlay_frames > 0 {
            self.cinematic_overlay_frames -= 1;
            if self.cinematic_overlay_frames == 0 {
                self.last_applied_cinematic_text = None;
                self.last_applied_cinematic_remaining_ms = None;
                self.cinematic_overlay_font = None;
            }
        }
    }

    /// Wave 964: presentation selection residual → InGameUI (host empty dual-world).
    pub fn apply_presentation_selection_residual(
        &mut self,
        units: Vec<crate::gui::ingame_ui::PresentationSelectedUnitResidual>,
    ) {
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            {
                let guard = ui;
                guard.set_presentation_selection_residual(units);
            }
        }
    }

    /// Wave 966: stamp presentation unit catalog residual for host select-similar.
    pub fn apply_presentation_unit_catalog(
        &mut self,
        units: Vec<crate::gui::ingame_ui::PresentationUnitCatalogEntry>,
    ) {
        // Wave 973: `presentation_translator_residual::set_translator_presentation_residual`
        // only retains state in `#[cfg(test)]`; under `#[cfg(not(test))]` it allocates and
        // immediately drops a temporary `Arc<RwLock<_>>`.
        #[cfg(test)]
        {
            let translator_catalog: Vec<
                crate::presentation_translator_residual::TranslatorCatalogEntry,
            > = units
                .iter()
                .map(
                    |u| crate::presentation_translator_residual::TranslatorCatalogEntry {
                        object_id: u.object_id,
                        template_name: u.template_name.clone(),
                        team_name: u.team_name.clone(),
                        selectable: u.selectable,
                        kind_names: u.kind_names.clone(),
                        special_power_ready: u.special_power_ready,
                        special_power_module_states: u.special_power_module_states.clone(),
                        position: u.position,
                        orientation: u.orientation,
                        disabled: u.disabled,
                        under_construction: u.under_construction,
                        construction_percent: u.construction_percent,
                        max_garrison: u.max_garrison,
                        occupant_count: u.occupant_count,
                        rappeller_count: u.rappeller_count,
                        ocl_timer_seconds: u.ocl_timer_seconds,
                        sold: u.sold,
                        script_unsellable: u.script_unsellable,
                        unselectable: u.unselectable,
                        destroyed: u.destroyed,
                        masked: u.masked,
                        effectively_stealthed: u.effectively_stealthed,
                        // Wave 1041: disguise residual.
                        disguised: u.disguised,
                        disguise_as_template: u.disguise_as_template.clone(),
                        disguise_as_team: u.disguise_as_team.clone(),
                        airborne_target: u.airborne_target,
                        shroud_status: u.shroud_status as u8,
                        slaver_object_id: u.slaver_object_id,
                        health_current: u.health_current,
                        health_maximum: u.health_maximum,
                        veterancy_overlay: u.veterancy_overlay.clone(),
                        production_progress: u.production_progress,
                        production_template: u.production_template.clone(),
                        production_paused: u.production_paused,
                        command_set_name: u.command_set_name.clone(),
                        // Wave 1055: hotkey group residual.
                        hotkey_group: u.hotkey_group,
                        caption: u.caption.clone(),
                    },
                )
                .collect();
            let local_team = if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                ui.presentation_local_team_name().to_string()
            } else {
                String::new()
            };
            crate::presentation_translator_residual::set_translator_presentation_residual(
                local_team,
                translator_catalog,
            );
        }

        // Wave 1055: stamp control-group residual onto drawable presentation shell.
        for u in &units {
            if let Some(did) = self
                .drawables
                .drawable_object_map
                .get(&u.object_id)
                .copied()
            {
                if let Some(drawable) = self.drawables.drawable_map.get_mut(&did) {
                    if let Some(basic) = drawable
                        .as_any_mut()
                        .downcast_mut::<crate::drawable::drawable::BasicDrawable>()
                    {
                        basic.set_presentation_hotkey_group(u.hotkey_group);
                        basic.set_presentation_sold(u.sold);
                    }
                }
            }
        }

        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            {
                let guard = ui;
                guard.set_presentation_unit_catalog(units);
            }
        }
    }

    /// Mutable catalog access for the host shell's in-place per-tick sync.
    pub fn presentation_unit_catalog_entries_mut(
        &mut self,
    ) -> Option<&mut Vec<crate::gui::ingame_ui::PresentationUnitCatalogEntry>> {
        self.subsystem_manager
            .in_game_ui
            .as_mut()
            .map(|ui| ui.presentation_unit_catalog_mut())
    }

    /// Post-sync half of `apply_presentation_unit_catalog` for the in-place
    /// path: stamp hotkey/sold residuals onto drawables and refresh the
    /// test-only translator residual from the now-current catalog. Must run
    /// exactly when the in-place pass changed any entry, mirroring the
    /// rebuild path's side effects one-for-one.
    pub fn finish_presentation_unit_catalog_sync(&mut self, stamp_drawables: bool) {
        #[cfg(test)]
        {
            let units = self
                .subsystem_manager
                .in_game_ui
                .as_ref()
                .map(|ui| ui.presentation_unit_catalog())
                .unwrap_or(&[]);
            let translator_catalog: Vec<
                crate::presentation_translator_residual::TranslatorCatalogEntry,
            > = units
                .iter()
                .map(
                    |u| crate::presentation_translator_residual::TranslatorCatalogEntry {
                        object_id: u.object_id,
                        template_name: u.template_name.clone(),
                        team_name: u.team_name.clone(),
                        selectable: u.selectable,
                        kind_names: u.kind_names.clone(),
                        special_power_ready: u.special_power_ready,
                        special_power_module_states: u.special_power_module_states.clone(),
                        position: u.position,
                        orientation: u.orientation,
                        disabled: u.disabled,
                        under_construction: u.under_construction,
                        construction_percent: u.construction_percent,
                        max_garrison: u.max_garrison,
                        occupant_count: u.occupant_count,
                        rappeller_count: u.rappeller_count,
                        ocl_timer_seconds: u.ocl_timer_seconds,
                        sold: u.sold,
                        script_unsellable: u.script_unsellable,
                        unselectable: u.unselectable,
                        destroyed: u.destroyed,
                        masked: u.masked,
                        effectively_stealthed: u.effectively_stealthed,
                        disguised: u.disguised,
                        disguise_as_template: u.disguise_as_template.clone(),
                        disguise_as_team: u.disguise_as_team.clone(),
                        airborne_target: u.airborne_target,
                        shroud_status: u.shroud_status as u8,
                        slaver_object_id: u.slaver_object_id,
                        health_current: u.health_current,
                        health_maximum: u.health_maximum,
                        veterancy_overlay: u.veterancy_overlay.clone(),
                        production_progress: u.production_progress,
                        production_template: u.production_template.clone(),
                        production_paused: u.production_paused,
                        command_set_name: u.command_set_name.clone(),
                        hotkey_group: u.hotkey_group,
                        caption: u.caption.clone(),
                    },
                )
                .collect();
            let local_team = self
                .subsystem_manager
                .in_game_ui
                .as_ref()
                .map(|ui| ui.presentation_local_team_name().to_string())
                .unwrap_or_default();
            crate::presentation_translator_residual::set_translator_presentation_residual(
                local_team,
                translator_catalog,
            );
        }

        // Wave 1055: stamp control-group residual onto drawable presentation shell.
        let catalog: &[_] = self
            .subsystem_manager
            .in_game_ui
            .as_ref()
            .map(|ui| ui.presentation_unit_catalog())
            .unwrap_or(&[]);
        // Collect the stamps first: catalog lives inside the UI subsystem
        // while the drawables borrow is exclusive. `BasicDrawable` starts at
        // hotkey -1 / sold false, so unchanged entries stamp back the values
        // already present; the caller gates this loop to observable changes.
        let stamps: Vec<(u32, i8, bool)> = if !stamp_drawables {
            Vec::new()
        } else {
            catalog
            .iter()
            .map(|u| (u.object_id, u.hotkey_group, u.sold))
            .collect()
        };
        for (object_id, hotkey_group, sold) in stamps {
            if let Some(did) = self
                .drawables
                .drawable_object_map
                .get(&object_id)
                .copied()
            {
                if let Some(drawable) = self.drawables.drawable_map.get_mut(&did) {
                    if let Some(basic) = drawable
                        .as_any_mut()
                        .downcast_mut::<crate::drawable::drawable::BasicDrawable>()
                    {
                        basic.set_presentation_hotkey_group(hotkey_group);
                        basic.set_presentation_sold(sold);
                    }
                }
            }
        }
    }

    /// Wave 968: stamp local player team residual for host ownership queries.
    pub fn apply_presentation_local_team_name(&mut self, team_name: impl Into<String>) {
        let team_name = team_name.into();
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            #[cfg(test)]
            {
                let guard = ui;
                guard.set_presentation_local_team_name(team_name.clone());
                // Wave 973: refresh translator residual local team, keep catalog.
                let catalog: Vec<_> = guard
                    .presentation_unit_catalog()
                    .iter()
                    .map(
                        |u| crate::presentation_translator_residual::TranslatorCatalogEntry {
                            object_id: u.object_id,
                            template_name: u.template_name.clone(),
                            team_name: u.team_name.clone(),
                            selectable: u.selectable,
                            kind_names: u.kind_names.clone(),
                            special_power_ready: u.special_power_ready,
                            special_power_module_states: u.special_power_module_states.clone(),
                            position: u.position,
                            orientation: u.orientation,
                            disabled: u.disabled,
                            under_construction: u.under_construction,
                            construction_percent: u.construction_percent,
                            max_garrison: u.max_garrison,
                            occupant_count: u.occupant_count,
                            rappeller_count: u.rappeller_count,
                            ocl_timer_seconds: u.ocl_timer_seconds,
                            sold: u.sold,
                            script_unsellable: u.script_unsellable,
                            unselectable: u.unselectable,
                            destroyed: u.destroyed,
                            masked: u.masked,
                            effectively_stealthed: u.effectively_stealthed,
                            // Wave 1041: disguise residual.
                            disguised: u.disguised,
                            disguise_as_template: u.disguise_as_template.clone(),
                            disguise_as_team: u.disguise_as_team.clone(),
                            airborne_target: u.airborne_target,
                            shroud_status: u.shroud_status as u8,
                            slaver_object_id: u.slaver_object_id,
                            health_current: u.health_current,
                            health_maximum: u.health_maximum,
                            veterancy_overlay: u.veterancy_overlay.clone(),
                            production_progress: u.production_progress,
                            production_template: u.production_template.clone(),
                            production_paused: u.production_paused,
                            command_set_name: u.command_set_name.clone(),
                            // Wave 1055: hotkey group residual.
                            hotkey_group: u.hotkey_group,
                            caption: u.caption.clone(),
                        },
                    )
                    .collect();
                crate::presentation_translator_residual::set_translator_presentation_residual(
                    team_name, catalog,
                );
            }
            #[cfg(not(test))]
            {
                ui.set_presentation_local_team_name(team_name);
            }
        } else {
            #[cfg(test)]
            crate::presentation_translator_residual::set_translator_presentation_residual(
                team_name,
                Vec::new(),
            );
            #[cfg(not(test))]
            let _ = team_name;
        }
    }

    /// C++ HintSpy.cpp:26-35 — live host has no MessageStream mouseover
    /// messages, so Main calls this from SelectionXlat-equivalent hover.
    pub fn create_mouseover_hint(
        &mut self,
        drawable_id: Option<u32>,
        is_location_hint: bool,
        logic_frame: u32,
        facts: &crate::gui::ingame_ui::ReceivingMouseoverFacts,
    ) {
        if let (Some(ui), Some(mouse)) = (
            self.subsystem_manager.in_game_ui.as_mut(),
            self.subsystem_manager.input_mouse.as_mut(),
        ) {
            ui.create_mouseover_hint(
                drawable_id,
                is_location_hint,
                logic_frame,
                self.frame,
                mouse,
                facts,
                &mut self.drawable_manager,
            );
        }
    }

    /// C++ InGameUI.cpp:2462 — TheRecorder playback + LookAtXlat
    /// `hasMouseMovedRecently`. Live host owns both signals and must stamp
    /// leftover InGameUI before `create_mouseover_hint`.
    pub fn feed_look_at_replay_hover_gate(&mut self, playback: bool, mouse_moved_recently: bool) {
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            {
                let guard = ui;
                guard.set_recorder_playback_active(playback);
                guard.set_look_at_mouse_moved_recently(mouse_moved_recently);
            }
        }
    }
}
