//! State of the bar that belongs to this client.

use std::collections::HashMap;

use super::{
    CommandBar, CommandButton, ControlBarViewport, NativeObserverRoster, PromotionFacts,
    PromotionScreen, PromotionScreenRequest, ShortcutBar,
};
use crate::display::image::ImageCollection;
use crate::gui::ui_effects::UiEffects;
use game_engine::common::ini::command_definitions::CommandDefinitions;
use game_engine::common::ini::ini_mapped_image::OwnedMappedImages;

/// Local display preference. Never part of a save or a recorded command.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NativeHudPosition {
    #[default]
    Bottom,
    Right,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlBarStage {
    #[default]
    Default,
    Low,
    Hidden,
}

/// What one presentation frame tells the bar.
pub struct ControlBarFrame<'a> {
    pub definitions: Option<&'a CommandDefinitions>,
    pub player_id: u32,
    pub commands: CommandBar,
    pub shortcuts: ShortcutBar,
    pub promotions: &'a PromotionFacts,
    /// Buttons that the match's scripts flash, with their flash counts.
    pub cameo_flashes: &'a [(String, i32)],
    pub logic_frame: u32,
    pub game_ending: bool,
    /// Present while the local player is a spectator.
    pub roster: Option<&'a NativeObserverRoster>,
}

#[derive(Default)]
pub struct ControlBar {
    definitions: Option<CommandDefinitions>,
    artwork: Option<OwnedMappedImages>,
    pub(super) player_id: u32,
    pub(super) commands: CommandBar,
    pub(super) shortcuts: ShortcutBar,
    pub(super) promotions: PromotionScreen,
    /// Flashes left per button. A button that is done flashing stays at zero.
    flashes: HashMap<String, i32>,
    pub(super) observer_mode: bool,
    pub(super) observer_target: Option<i32>,
    stage: ControlBarStage,
    position: NativeHudPosition,
}

impl ControlBar {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget the previous match. Definitions, artwork and the display
    /// position stay.
    pub fn reset(&mut self) {
        *self = Self {
            definitions: self.definitions.take(),
            artwork: self.artwork.take(),
            position: self.position,
            observer_mode: self.observer_mode,
            ..Self::default()
        };
    }

    /// C++ ControlBar.cpp:2740-2765: a new local player starts without buttons.
    pub fn reset_for_local_player(&mut self, observer: bool) {
        self.observer_mode = observer;
        self.observer_target = None;
        self.commands = CommandBar::default();
    }

    /// The authored buttons of the match that this bar shows.
    pub fn set_definitions(&mut self, definitions: CommandDefinitions) {
        self.definitions = Some(definitions);
    }

    pub(super) fn authored_button(&self, name: &str) -> Option<CommandButton> {
        self.definitions.as_ref()?.find_command_button(name)
    }

    pub fn set_receiving_cameo_images(&mut self, images: &OwnedMappedImages) {
        self.artwork = Some(images.clone());
    }

    /// A restored match gets its own copy of the original interface artwork.
    pub fn fresh_ui_image_collection(&self) -> Option<ImageCollection> {
        self.artwork.as_ref().map(ImageCollection::from_owned_mapped_images)
    }

    /// Show a new frame.
    pub fn present(&mut self, frame: ControlBarFrame<'_>, effects: &mut UiEffects<'_>) {
        if let Some(definitions) = frame.definitions {
            self.set_definitions(definitions.clone());
        }
        self.player_id = frame.player_id;
        self.commands = frame.commands;
        self.shortcuts = frame.shortcuts;
        self.promotions.show(frame.promotions);
        match effects.ui_mut().promotion_screen_request.take() {
            Some(PromotionScreenRequest::Hide) => self.hide_purchase_science(),
            Some(PromotionScreenRequest::Toggle) => self.toggle_purchase_science(frame.game_ending),
            None => {}
        }
        if self.observer_mode {
            if frame.roster.is_some_and(|roster| self.observer_target_owned(roster).is_none()) {
                self.clear_observer_target_owned();
            }
            return;
        }
        // A frame keeps naming a flash while it runs here, so it only starts one.
        for (name, count) in frame.cameo_flashes {
            if *count > 0 && !self.flashes.contains_key(name) {
                self.start_cameo_flash(name, *count);
            }
        }
        self.advance_flashes(effects.client_frame.unwrap_or(frame.logic_frame));
    }

    /// C++ `ScriptActions::doCameoFlash`.
    pub fn start_cameo_flash(&mut self, command_name: &str, count: i32) {
        match self.authored_button(command_name) {
            Some(button) => _ = self.flashes.insert(button.name, count.max(0)),
            None => log::warn!("a script flashes the unknown command button '{command_name}'"),
        }
    }

    /// C++ ControlBar.cpp:1438-1470: one flash every tenth client frame, for
    /// buttons on the bar.
    fn advance_flashes(&mut self, client_frame: u32) {
        if client_frame % 10 != 0 {
            return;
        }
        for slot in &self.commands.slots {
            if let Some(count) = self.flashes.get_mut(&slot.command_name) {
                *count = (*count - 1).max(0);
            }
        }
    }

    pub(super) fn flash_count(&self, command_name: &str) -> i32 {
        self.flashes.get(command_name).copied().unwrap_or(0)
    }

    pub fn set_native_position(&mut self, position: NativeHudPosition) {
        self.position = position;
    }

    pub fn native_left(&self) -> bool {
        self.position == NativeHudPosition::Left
    }

    pub fn native_side(&self) -> bool {
        self.position != NativeHudPosition::Bottom
    }

    pub fn get_control_bar_stage(&self) -> ControlBarStage {
        self.stage
    }

    /// Same logical-pixel geometry for GPUI drawing and the camera. The
    /// separate status strip occupies another 34 points above the grid.
    pub fn native_grid_height(width: f32) -> f32 {
        (width * 0.14).clamp(90., 174.).round()
    }

    /// Logical height shared by command buttons, radar, overlays and camera.
    pub fn native_panel_height(&self, width: f32) -> f32 {
        if self.stage == ControlBarStage::Low {
            (width * 0.09).clamp(84., 112.).round()
        } else {
            Self::native_grid_height(width)
        }
    }

    /// Full-height GPUI sidebar width in logical pixels. A cap relative to
    /// window width preserves battlefield space in narrow or tall windows.
    pub fn native_side_width(&self, width: f32, height: f32) -> f32 {
        let density = if self.stage == ControlBarStage::Low { 0.84 } else { 1. };
        (width * 0.32).min(((height * 0.255).clamp(176., 480.) * density).max(156.)).round()
    }

    /// The compact layout keeps every command, including the two queue rows.
    pub fn toggle_native_density(&mut self, viewport: &mut dyn ControlBarViewport) {
        self.stage = match self.stage {
            ControlBarStage::Hidden => return,
            ControlBarStage::Low => ControlBarStage::Default,
            ControlBarStage::Default => ControlBarStage::Low,
        };
        self.sync_native_viewport(viewport);
    }

    /// Every dock floats over a full-window battlefield, as the original bar
    /// does. Reserving a strip would leave black gaps between its parts.
    pub fn sync_native_viewport(&self, viewport: &mut dyn ControlBarViewport) {
        let (width, height) = viewport.display_size();
        viewport.set_native_rect(0, (width as i32).max(1), (height as i32).max(1));
    }

    pub fn show(&mut self, viewport: &mut dyn ControlBarViewport) {
        self.stage = ControlBarStage::Default;
        self.sync_native_viewport(viewport);
    }

    pub fn hide(&mut self, viewport: &mut dyn ControlBarViewport) {
        self.hide_purchase_science();
        self.stage = ControlBarStage::Hidden;
        self.sync_native_viewport(viewport);
    }

    pub fn toggle(&mut self, viewport: &mut dyn ControlBarViewport) {
        if self.stage == ControlBarStage::Hidden {
            self.show(viewport);
        } else {
            self.hide(viewport);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct View {
        size: (u32, u32),
        rect: Option<(i32, i32, i32)>,
    }

    impl ControlBarViewport for View {
        fn display_size(&self) -> (u32, u32) {
            self.size
        }
        fn set_height_px(&mut self, _: i32) {
            panic!("the bar sets the whole rectangle");
        }
        fn set_native_rect(&mut self, x: i32, width: i32, height: i32) {
            self.rect = Some((x, width, height));
        }
    }

    #[test]
    fn every_layout_keeps_the_whole_battlefield_visible() {
        for position in [NativeHudPosition::Bottom, NativeHudPosition::Left, NativeHudPosition::Right] {
            for size in [(640, 480), (1280, 720), (3840, 2160)] {
                let mut view = View { size, rect: None };
                let mut bar = ControlBar::new();
                bar.set_native_position(position);
                bar.show(&mut view);
                bar.toggle_native_density(&mut view);
                assert_eq!(view.rect, Some((0, size.0 as i32, size.1 as i32)));
                let width = size.0 as f32;
                assert!(bar.native_panel_height(width) < ControlBar::native_grid_height(width));
            }
        }
    }

    #[test]
    fn density_does_not_bring_back_a_hidden_bar() {
        let mut view = View { size: (800, 600), rect: None };
        let mut bar = ControlBar::new();
        bar.toggle_purchase_science(false);
        bar.hide(&mut view);
        bar.toggle_native_density(&mut view);
        assert_eq!(bar.get_control_bar_stage(), ControlBarStage::Hidden);
        assert!(!bar.get_science_state().is_visible);
        bar.toggle(&mut view);
        assert_eq!(bar.get_control_bar_stage(), ControlBarStage::Default);
    }

    #[test]
    fn reset_keeps_the_display_position() {
        let mut bar = ControlBar::new();
        bar.set_native_position(NativeHudPosition::Left);
        bar.player_id = 4;
        bar.toggle_purchase_science(false);
        bar.reset();
        assert!(bar.native_left());
        assert_eq!(bar.player_id, 0);
        assert!(!bar.get_science_state().is_visible);
    }
}
