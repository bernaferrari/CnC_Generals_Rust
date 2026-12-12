//! Lexical WND draw services for one actual receiving UI device and tree.
//! A missing renderer is an explicit headless capability; it never selects a
//! different client's device. The manager loan is installed by draw_all for
//! immutable traversal and ends before transition state is mutably visited.
use super::{UIRenderer, window_manager::WindowManager};
use crate::display::display_fx::DisplayDrawFacts;

pub struct WindowDrawContext<'a> {
    pub shell_scheme: Option<&'a crate::gui::shell::ShellMenuSchemeManager>,
    pub renderer: Option<&'a mut UIRenderer>,
    pub display: DisplayDrawFacts,
    pub ime: Option<&'a crate::gui::ime_manager::ImeManager>,
    /// Subtrees painted by a native overlay for this frame only. The WND tree
    /// retains visibility, focus, hit testing and all gadget callbacks.
    pub delegated_windows: &'a [i32],
    pub manager: Option<&'a WindowManager>,
    /// Mutable texture cache owned by the receiving client for this draw.
    pub receiving_images: Option<&'a mut crate::display::image::ImageCollection>,
    /// Explicit owner-derived Energy facts for a hosted PowerWindow draw.
    /// The outer `Some` marks this callback as receiving-context work; an
    /// inner `None` means that owner has no selected/local player. Standalone
    /// Core callbacks leave this unset and keep their compatibility lookup.
    pub receiving_power: Option<Option<ReceivingPowerObservation>>,
    /// Visible `win_draw_image` submits recorded by this draw pass (tests read
    /// this when no GPU renderer is bound).
    pub win_draw_image_commands: usize,
    /// Shipped gadget/HUD draw ops recorded by this draw pass even when no
    /// UIRenderer/GPU is bound.
    pub shipped_ui_draw_commands: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReceivingPowerObservation {
    pub production: i32,
    pub consumption: i32,
    pub rules: game_engine::common::ini::ini_game_data::PowerBarRules,
}
impl<'a> WindowDrawContext<'a> {
    pub fn new(renderer: Option<&'a mut UIRenderer>, display: DisplayDrawFacts) -> Self {
        Self {
            shell_scheme: None,
            renderer,
            display,
            manager: None,
            delegated_windows: &[],
            receiving_images: None,
            ime: None,
            receiving_power: None,
            win_draw_image_commands: 0,
            shipped_ui_draw_commands: 0,
        }
    }
    pub fn note_win_draw_image_command(&mut self) {
        self.win_draw_image_commands += 1;
    }
    pub fn note_shipped_ui_draw_commands(&mut self, count: usize) {
        self.shipped_ui_draw_commands += count;
    }
    pub fn set_receiving_images(&mut self, images: &'a mut crate::display::image::ImageCollection) {
        self.receiving_images = Some(images);
    }
    pub fn with_renderer<R>(
        &mut self,
        f: impl FnOnce(&mut UIRenderer, &DisplayDrawFacts) -> R,
    ) -> Option<R> {
        self.renderer
            .as_deref_mut()
            .map(|renderer| f(renderer, &self.display))
    }
}
impl Default for WindowDrawContext<'_> {
    fn default() -> Self {
        Self::new(None, DisplayDrawFacts::default())
    }
}
/// Missing tree is allowed for standalone/headless leaf calls. Production
/// draw_all supplies its actual shared manager loan, never an active slot.
pub fn with_draw_manager<R: Default>(
    manager: Option<&WindowManager>,
    f: impl FnOnce(&WindowManager) -> R,
) -> R {
    manager.map(f).unwrap_or_default()
}
