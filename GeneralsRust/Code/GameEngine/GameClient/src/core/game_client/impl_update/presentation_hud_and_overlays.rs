// Included by `game_client/impl_update.rs`: letterbox, captions and the in-game UI of this client.

impl GameClient {
    /// Apply presentation cinematic letterbox residual to GraphicsDisplay.
    ///
    /// C++ script camera letterbox residual without dual-owning Main RenderPipeline 3D draw.
    pub fn apply_presentation_cinematic_letterbox(&mut self, enabled: bool) {
        self.scripts.display.fx_mut().set_letterbox_enabled(enabled);
    }

    /// C++ `W3DDisplay::renderLetterBox` fade (LETTER_BOX_FADE_TIME = 1000 ms).
    pub fn letterbox_overlay_fade(&self) -> f32 {
        const LETTER_BOX_FADE_TIME_MS: f32 = 1000.0;
        let Some(start) = self.scripts.display.fx().letterbox_fade_start_time else {
            return if self.scripts.display.fx().letterbox_enabled() {
                1.0
            } else {
                0.0
            };
        };
        let t = (start.elapsed().as_millis() as f32 / LETTER_BOX_FADE_TIME_MS).clamp(0.0, 1.0);
        if self.scripts.display.fx().letterbox_enabled() {
            t
        } else {
            1.0 - t
        }
    }

    pub fn letterbox_overlay_enabled(&self) -> bool {
        self.scripts.display.fx().letterbox_enabled()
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
        if self.captions.military_caption.as_deref() == text {
            if incoming_ms > self.captions.military_caption_remaining_ms.unwrap_or(-1) {
                if let Some(text) = text {
                    self.push_presentation_military_caption(text, remaining_ms, frame);
                }
            }
            self.captions.military_caption_remaining_ms = remaining_ms;
            return;
        }
        self.captions.military_caption = text.map(|t| t.to_string());
        self.captions.military_caption_remaining_ms = remaining_ms;
        if let Some(text) = text {
            self.push_presentation_military_caption(text, remaining_ms, frame);
        }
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
        let ms = remaining_ms.unwrap_or(10_000).max(0);
        self.ui.ui_owner.with_manager(|manager| {
            self.shell.menu_manager.diplomacy_mut().update_briefing_text(text, false);
            ui.push_military_subtitle(text, ms, frame, manager);
        });
    }

    pub fn set_floating_texts(&mut self, texts: Vec<crate::gui::ingame_ui::FloatingText>) {
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            ui.floating_texts = texts;
        }
    }

    pub fn set_superweapon_timers(&mut self, timers: Vec<crate::gui::ingame_ui::SuperweaponTimer>) {
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            ui.superweapon_timers = timers;
        }
    }

    /// Presentation MoneyPickUp / world Anim2D residual → InGameUI postDraw.
    pub fn apply_presentation_world_anims(
        &mut self,
        host_epoch: u64,
        logic_frame: u32,
        game_paused: bool,
        entries: &[game_engine::common::world_animation::WorldAnimationPresentation],
    ) {
        self.effects.owned_world_animations.observe_owner(
            host_epoch,
            logic_frame,
            game_paused,
            entries,
        );
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            ui.world_anims.clear();
            ui.world_anims.extend_from_slice(entries);
        }
    }

    pub fn set_in_game_ui_subsystem(&mut self, mut ui: crate::gui::ingame_ui::InGameUi) {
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
    pub fn in_game_ui_subsystem(&self) -> Option<&crate::gui::ingame_ui::InGameUi> {
        self.subsystem_manager.in_game_ui.as_ref()
    }
    pub fn in_game_ui_subsystem_mut(
        &mut self,
    ) -> Option<&mut crate::gui::ingame_ui::InGameUi> {
        self.subsystem_manager.in_game_ui.as_mut()
    }

    /// Display a message through this client's HUD with its logic frame.
    pub fn push_hud_message_at(&mut self, message: String, frame: u32) -> bool {
        let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() else {
            return false;
        };
        ui.push_hud_message_at(message, frame);
        true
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
        if self.captions.cinematic_text.as_deref() == text {
            // C++ resets frames on every fire. Leftover remaining_ms jumps up
            // only when DISPLAY_CINEMATIC_TEXT re-arms the same string.
            if incoming_ms > self.captions.cinematic_remaining_ms.unwrap_or(-1) {
                self.arm_cinematic_overlay(remaining_ms, font);
            } else if let Some(font) = font.filter(|f| !f.is_empty()) {
                if self.captions.cinematic_overlay_font.as_deref() != Some(font) {
                    self.captions.cinematic_overlay_font = Some(font.to_string());
                }
            }
            self.captions.cinematic_remaining_ms = remaining_ms;
            return;
        }
        self.captions.cinematic_text = text.map(|t| t.to_string());
        self.captions.cinematic_remaining_ms = remaining_ms;
        let Some(_) = text else {
            self.captions.cinematic_overlay_font = None;
            self.captions.cinematic_overlay_frames = 0;
            return;
        };
        self.arm_cinematic_overlay(remaining_ms, font);
    }

    fn arm_cinematic_overlay(&mut self, remaining_ms: Option<i32>, font: Option<&str>) {
        self.captions.cinematic_overlay_font =
            font.filter(|f| !f.is_empty()).map(|f| f.to_string());
        // C++ frames = LOGICFRAMES_PER_SECOND * time; remaining_ms is the
        // live residual of that countdown.
        const LOGICFRAMES_PER_SECOND: u32 = 30;
        self.captions.cinematic_overlay_frames = remaining_ms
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

    /// C++ `m_cinematicTextFrames--` once per rendered frame.
    pub fn decrement_cinematic_overlay_frame(&mut self) {
        if self.captions.cinematic_overlay_frames > 0 {
            self.captions.cinematic_overlay_frames -= 1;
            if self.captions.cinematic_overlay_frames == 0 {
                self.captions.cinematic_text = None;
                self.captions.cinematic_remaining_ms = None;
                self.captions.cinematic_overlay_font = None;
            }
        }
    }

    /// What the cursor rests on, as the host found it in the world.
    pub fn show_hover(&mut self, hover: Option<crate::gui::ingame_ui::Hover>) {
        if let (Some(ui), Some(mouse)) = (
            self.subsystem_manager.in_game_ui.as_mut(),
            self.subsystem_manager.input_mouse.as_mut(),
        ) {
            ui.show_hover(hover, mouse);
        }
    }
}
