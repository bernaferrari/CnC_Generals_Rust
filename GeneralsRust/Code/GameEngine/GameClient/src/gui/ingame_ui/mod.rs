//! The in-game UI state of one client: messages, captions, timers, the hovered
//! object and the modes that decide what a click means.

mod cursor;
mod hud_text;
mod live_hud;

pub use cursor::MouseCursor;
pub use hud_text::{FloatingText, MessageText};
pub(crate) use live_hud::argb_to_rgba;
pub use live_hud::{LiveCountdownStyle, LiveHud};

use crate::game_text::GameText;
use crate::gui::control_bar::PromotionScreenRequest;
use crate::system::SubsystemInterface;
use game_engine::common::audio::AudioEventRts;
use game_engine::common::system::critical_section::write_or_recover;
use game_engine::common::system::radar::RadarPresentation;
use game_engine::common::world_animation::WorldAnimationPresentation;
use gamelogic::system::engine_stores::WorldServices;
use std::collections::VecDeque;
use std::sync::{Arc, RwLock, Weak};

/// C++ `InGameUI.h:622` MAX_UI_MESSAGES.
const MAX_MESSAGES: usize = 6;
/// C++ `InGameUI.cpp:899` GameMakeColor(255, 255, 255, 255).
const MESSAGE_COLOR1: u32 = 0xFFFF_FFFF;
/// Retail InGameUI.ini `MessageColor2` 180,180,255 (overrides the gray default).
const MESSAGE_COLOR2: u32 = 0xFFB4_B4FF;
/// C++ constructor default `m_messageDelayMS` (InGameUI.cpp:906).
const MESSAGE_DELAY_MS: i32 = 5000;

/// Countdown of one superweapon as the screen shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuperweaponTimer {
    pub name: String,
    pub countdown: String,
    pub ready: bool,
}

/// What the cursor rests on. Without a tooltip the object is still hovered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hover {
    pub object_id: u32,
    pub tooltip: Option<Tooltip>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tooltip {
    pub text: String,
    /// The owning player's color.
    pub color: Option<[u8; 4]>,
}

pub struct InGameUi {
    /// The logic world bound to this client. An unbound UI receives nothing.
    logic_world: Option<Weak<WorldServices>>,
    /// The owning client's text catalog, C++ `TheGameText`.
    game_text: Option<Arc<RwLock<GameText>>>,
    local_player_id: i32,
    pub eva: crate::eva::Eva,
    /// For the next update of the control bar.
    pub(crate) promotion_screen_request: Option<PromotionScreenRequest>,
    pub live_hud: LiveHud,
    /// Radar events drawn since the host last asked, per radar.
    radar_acknowledgments: Vec<(Arc<()>, Vec<(usize, Arc<()>)>)>,
    radar_presented_keys: Vec<Arc<()>>,
    radar_presentation: Option<Arc<RadarPresentation>>,
    /// Newest last.
    hud_messages: VecDeque<MessageText>,
    pub(crate) floating_texts: Vec<FloatingText>,
    pub(crate) world_anims: Vec<WorldAnimationPresentation>,
    pub(crate) superweapon_timers: Vec<SuperweaponTimer>,
    tooltips_disabled_until: u32,
    hovered_object_id: u32,
    /// Structure waiting for a place, and the builder that will raise it.
    pending_place: Option<(String, u32)>,
    attack_move_to_mode: bool,
    pub(crate) draw_rmb_scroll_anchor: bool,
    pub(crate) move_rmb_scroll_anchor: bool,
    input_enabled: bool,
    client_quiet: bool,
    mouse_cursor: MouseCursor,
}

impl Default for InGameUi {
    fn default() -> Self {
        Self {
            logic_world: None,
            game_text: None,
            local_player_id: 0,
            eva: Default::default(),
            promotion_screen_request: None,
            live_hud: LiveHud::new(),
            radar_acknowledgments: Vec::new(),
            radar_presented_keys: Vec::new(),
            radar_presentation: None,
            hud_messages: VecDeque::new(),
            floating_texts: Vec::new(),
            world_anims: Vec::new(),
            superweapon_timers: Vec::new(),
            tooltips_disabled_until: 0,
            hovered_object_id: 0,
            pending_place: None,
            attack_move_to_mode: false,
            draw_rmb_scroll_anchor: false,
            move_rmb_scroll_anchor: false,
            input_enabled: true,
            client_quiet: false,
            mouse_cursor: MouseCursor::Arrow,
        }
    }
}

/// The client and world this UI belongs to.
impl InGameUi {
    pub fn local_player_id(&self) -> i32 {
        self.local_player_id
    }

    pub fn set_local_player_id(&mut self, player_id: i32) {
        self.local_player_id = player_id;
    }

    /// Bind the logic world this client presents.
    pub fn bind_logic_world(
        &mut self,
        world: &Arc<WorldServices>,
    ) {
        self.logic_world = Some(Arc::downgrade(world));
    }

    /// The bound logic world, while it lives.
    pub fn logic_world(&self) -> Option<Arc<WorldServices>> {
        self.logic_world.as_ref().and_then(std::sync::Weak::upgrade)
    }

    /// Visibility queries for the logic world bound to this receiving UI.
    pub fn shroud_visibility(&self) -> Option<generals_sim::shroud::ShroudVisibility> {
        self.logic_world().map(|world| world.shroud_visibility())
    }

    /// Narrow shroud mutations for the logic world bound to this receiving UI.
    pub fn shroud_control(&self) -> Option<generals_sim::shroud::ShroudControl> {
        self.logic_world().map(|world| world.shroud_control())
    }

    /// C++ `TheAudio` of the engine this UI receives.
    pub fn the_audio(&self) -> Option<gamelogic::helpers::TheAudio> {
        self.logic_world().map(|world| gamelogic::helpers::TheAudio::of(&world))
    }

    pub fn admit_game_text(&mut self, store: Arc<RwLock<GameText>>) {
        self.game_text = Some(store);
    }

    /// C++ `TheGameText->fetch(key, &exists)` in the owning client's catalog.
    /// An unbound UI has no strings.
    pub fn game_text(&self, key: &str) -> (String, bool) {
        match self.game_text.as_deref() {
            Some(store) => write_or_recover(store).fetch_with_exists_owned(key),
            None => (format!("MISSING: '{}'", key.trim()), false),
        }
    }

    /// End everything that belongs to one match. Bindings and authored styles stay.
    pub fn clear_runtime_state(&mut self) {
        self.live_hud.reset();
        *self = Self {
            logic_world: self.logic_world.take(),
            game_text: self.game_text.take(),
            local_player_id: self.local_player_id,
            eva: std::mem::take(&mut self.eva),
            live_hud: std::mem::take(&mut self.live_hud),
            tooltips_disabled_until: self.tooltips_disabled_until,
            ..Self::default()
        };
    }
}

/// Messages and captions.
impl InGameUi {
    /// Show `text`, or the string it names.
    pub fn message(&mut self, text: &str, frame: u32) {
        let (fetched, exists) = self.game_text(text);
        self.push_hud_message_at(if exists { fetched } else { text.to_string() }, frame);
    }

    pub fn push_hud_message_at(&mut self, text: String, frame: u32) {
        self.expire_hud_messages(frame);
        // Ten men lost in one volley are one line with a count.
        let said = self.hud_messages.iter().enumerate()
            .find_map(|(i, line)| Some((i, hud_text::times_said(&line.text, &text)?)));
        if let Some((i, times)) = said
            && let Some(mut line) = self.hud_messages.remove(i)
        {
            line.text = format!("{text} x{}", times + 1);
            line.color = line.original_color;
            line.creation_frame = frame;
            self.hud_messages.push_back(line);
            return;
        }
        let newest = self.hud_messages.back().map(|line| line.color);
        let color = hud_text::next_message_color(newest, MESSAGE_COLOR1, MESSAGE_COLOR2);
        if self.hud_messages.len() == MAX_MESSAGES {
            self.hud_messages.pop_front();
        }
        self.hud_messages.push_back(MessageText {
            text,
            color,
            original_color: color,
            creation_frame: frame,
        });
    }

    /// Fade old messages and drop the ones that are gone.
    pub fn expire_hud_messages(&mut self, frame: u32) {
        let timeout = hud_text::message_timeout_frames(MESSAGE_DELAY_MS);
        self.hud_messages.retain_mut(|line| {
            let age = frame.saturating_sub(line.creation_frame);
            let original = (line.original_color >> 24) as u8;
            let alpha = hud_text::message_alpha_at_age(original, age, timeout);
            line.color = u32::from(alpha) << 24 | line.original_color & 0x00FF_FFFF;
            alpha > 0
        });
    }

    pub fn hud_messages(&self) -> &VecDeque<MessageText> {
        &self.hud_messages
    }

    pub fn clear_hud_messages(&mut self) {
        self.hud_messages.clear();
    }

    /// Type a military caption. Tooltips stay away while it is shown.
    pub fn push_military_subtitle(
        &mut self,
        label: &str,
        duration_ms: i32,
        frame: u32,
        manager: &crate::gui::ui_state::UiState,
    ) {
        self.live_hud.start_military_subtitle(label, duration_ms, frame, manager);
        let duration_frames = (duration_ms.max(0) as u32).saturating_mul(30) / 1000;
        self.disable_tooltips_until(frame.saturating_add(duration_frames));
    }

    /// C++ `InGameUI::militarySubtitle` typing clicks for the live HUD
    /// caption, in the engine this UI presents.
    pub(crate) fn play_typing_sounds(&mut self) {
        let typed = self.live_hud.take_typing_sounds();
        if typed == 0 {
            return;
        }
        let Some(audio) = self.the_audio() else {
            return;
        };
        let event =
            AudioEventRts::with_event_name("MilitarySubtitlesTyping");
        for _ in 0..typed {
            let _ = audio.add_audio_event(&event);
        }
    }
}

/// Radar events.
impl InGameUi {
    pub fn admit_radar_draw(
        &mut self,
        radar: &RadarPresentation,
    ) -> usize {
        if !self
            .radar_presentation
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current.identity(), radar.identity()))
        {
            return 0;
        }
        self.radar_presented_keys.retain(|old| {
            radar
                .event_keys()
                .iter()
                .any(|(_, identity, _, _)| Arc::ptr_eq(old, identity))
        });
        let mut events = Vec::new();
        let mut chirps = 0;
        for (index, identity, played, beacon) in radar.event_keys() {
            if !played
                && !self
                    .radar_presented_keys
                    .iter()
                    .any(|old| Arc::ptr_eq(old, identity))
            {
                self.radar_presented_keys.push(identity.clone());
                events.push((*index, identity.clone()));
                chirps += usize::from(!*beacon);
            }
        }
        if !events.is_empty() {
            self.radar_acknowledgments
                .push((radar.identity().clone(), events));
        }
        chirps
    }
    pub fn take_radar_acknowledgments(&mut self) -> Vec<(Arc<()>, Vec<(usize, Arc<()>)>)> {
        std::mem::take(&mut self.radar_acknowledgments)
    }
    pub fn radar_presentation(
        &self,
    ) -> Option<Arc<RadarPresentation>> {
        self.radar_presentation.clone()
    }
    pub fn set_radar_presentation(
        &mut self,
        radar: Arc<RadarPresentation>,
    ) {
        if !self
            .radar_presentation
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old.identity(), radar.identity()))
        {
            self.radar_presented_keys.clear();
        }
        self.radar_presentation = Some(radar);
    }
}

/// Cursor and input modes.
impl InGameUi {
    pub fn disable_tooltips_until(&mut self, frame: u32) {
        self.tooltips_disabled_until = self.tooltips_disabled_until.max(frame);
    }

    pub fn tooltips_disabled_at(&self, frame: u32) -> bool {
        frame < self.tooltips_disabled_until
    }

    /// Object under the cursor, 0 for none.
    pub fn hovered_object_id(&self) -> u32 {
        self.hovered_object_id
    }

    /// C++ `createMouseoverHint` (InGameUI.cpp:2256-2459): show what the cursor
    /// rests on. Another object starts the tooltip delay again.
    pub(crate) fn show_hover(&mut self, hover: Option<Hover>, mouse: &mut crate::input::Mouse) {
        let (object_id, tooltip) = match hover {
            Some(hover) => (hover.object_id, hover.tooltip),
            None => (0, None),
        };
        match tooltip {
            Some(tip) => mouse.set_cursor_tooltip(tip.text, Some(-1), tip.color, None),
            None => mouse.set_cursor_tooltip(String::new(), None, None, None),
        }
        if object_id != self.hovered_object_id {
            mouse.reset_tooltip_delay();
        }
        self.hovered_object_id = object_id;
    }

    /// A drawable of this object is gone.
    pub(crate) fn disregard_object(&mut self, object_id: u32) {
        if self.hovered_object_id == object_id {
            self.hovered_object_id = 0;
        }
    }

    pub fn place_build_available(&mut self, template: Option<String>, builder: Option<u32>) {
        self.pending_place = template.map(|template| (template, builder.unwrap_or(0)));
    }

    /// Structure waiting for a place, and the builder that will raise it.
    pub fn pending_place(&self) -> Option<(&str, u32)> {
        self.pending_place.as_ref().map(|(template, builder)| (template.as_str(), *builder))
    }

    pub fn is_in_attack_move_to_mode(&self) -> bool {
        self.attack_move_to_mode
    }

    pub fn set_attack_move_to_mode(&mut self, enabled: bool) {
        self.attack_move_to_mode = enabled;
    }

    pub fn get_input_enabled(&self) -> bool {
        self.input_enabled
    }

    pub fn set_input_enabled(&mut self, enabled: bool) {
        self.input_enabled = enabled;
    }

    pub fn set_client_quiet(&mut self, quiet: bool) {
        self.client_quiet = quiet;
    }

    pub fn is_client_quiet(&self) -> bool {
        self.client_quiet
    }

    /// The cursor that replays record with the camera.
    pub fn mouse_cursor(&self) -> MouseCursor {
        self.mouse_cursor
    }

    pub fn set_mouse_cursor(&mut self, cursor: MouseCursor) {
        self.mouse_cursor = cursor;
    }

    /// Open or close the general's promotion panel at the next bar update.
    pub fn toggle_purchase_science(&mut self) {
        self.promotion_screen_request = Some(PromotionScreenRequest::Toggle);
    }
}

impl SubsystemInterface for InGameUi {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        use crate::gui::font::FontDesc;
        use game_engine::common::ini::ini_language;

        // Both entries belong to the same lock. A queued command-button
        // writer would block a second read while waiting for the first.
        let common = game_engine::common::common_services::common_services();
        let ui = common.ini.ui_defs.read();
        let settings = &ui.in_game_ui;
        let language = &ui.global_language;
        let mut countdown = LiveCountdownStyle::default();
        let color = settings.military_caption_color;
        let mut fonts = [
            FontDesc::new(
                &settings.military_caption_title_font,
                settings.military_caption_title_point_size,
                settings.military_caption_title_bold,
            ),
            FontDesc::new(
                &settings.military_caption_font,
                settings.military_caption_point_size,
                settings.military_caption_bold,
            ),
        ];
        let resolution_adjustment = language.resolution_font_size_adjustment;
        for (font, localized) in fonts.iter_mut().zip([
            &language.military_caption_title_font,
            &language.military_caption_font,
        ]) {
            if !localized.name.is_empty() && *localized != ini_language::FontDesc::default()
            {
                *font = FontDesc::new(&localized.name, localized.size, localized.bold);
            }
        }
        self.live_hud.set_caption_style(
            (
                settings.military_caption_position.x as f32,
                settings.military_caption_position.y as f32,
            ),
            ((color.alpha as u32) << 24)
                | ((color.red as u32) << 16)
                | ((color.green as u32) << 8)
                | color.blue as u32,
            fonts,
            resolution_adjustment,
        );

        countdown.superweapon_position = (
            settings.superweapon_position.x,
            settings.superweapon_position.y,
        );
        countdown.superweapon_flash_duration =
            settings.superweapon_flash_duration.max(0.0) as u32;
        countdown.superweapon_flash_color = settings.superweapon_flash_color;
        if settings.superweapon_normal_point_size > 0 {
            countdown.superweapon_normal_point_size =
                settings.superweapon_normal_point_size as f32;
        }
        if settings.superweapon_ready_point_size > 0 {
            countdown.superweapon_ready_point_size =
                settings.superweapon_ready_point_size as f32;
        }
        countdown.named_timer_position = (
            settings.named_timer_position.x,
            settings.named_timer_position.y,
        );
        countdown.named_timer_flash_duration = settings.named_timer_flash_duration as i32;
        countdown.named_timer_normal_color = settings.named_timer_normal_color;
        countdown.named_timer_ready_color = settings.named_timer_ready_color;
        countdown.named_timer_flash_color = settings.named_timer_flash_color;
        if settings.named_timer_normal_point_size > 0 {
            countdown.named_timer_normal_point_size =
                settings.named_timer_normal_point_size as f32;
        }
        if settings.named_timer_ready_point_size > 0 {
            countdown.named_timer_ready_point_size =
                settings.named_timer_ready_point_size as f32;
        }

        let caption_speed = language.military_caption_speed;
        let is_authored = |font: &ini_language::FontDesc| {
            !font.name.is_empty() && *font != ini_language::FontDesc::default()
        };
        for (size, font) in [
            (&mut countdown.superweapon_normal_point_size, &language.superweapon_countdown_normal_font),
            (&mut countdown.superweapon_ready_point_size, &language.superweapon_countdown_ready_font),
            (&mut countdown.named_timer_normal_point_size, &language.named_timer_countdown_normal_font),
            (&mut countdown.named_timer_ready_point_size, &language.named_timer_countdown_ready_font),
        ] {
            if is_authored(font) && font.size > 0 {
                *size = font.size as f32;
            }
        }
        drop(ui);
        self.live_hud.set_caption_speed(caption_speed);
        self.live_hud.set_countdown_style(countdown);
        self.clear_runtime_state();
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.clear_runtime_state();
        self.tooltips_disabled_until = 0;
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        Err("the in-game UI has no update of its own".into())
    }
}

#[cfg(test)]
mod tests;
