//! The command bar: the buttons of the current selection, the special-power
//! shortcuts, the promotion screen and the observed player.
//!
//! Main evaluates the buttons once per presentation frame (see
//! `generals_sim::command`). This module keeps what belongs to this client:
//! artwork, size and position, cameo flashes and the open promotion screen. A
//! press is returned to the caller, which turns it into an order.

mod bar;
mod commands;
mod observer;
mod promotions;
mod viewport;

pub use bar::{ControlBar, ControlBarFrame, ControlBarStage, NativeHudPosition};
pub use commands::{ButtonPress, NativeCommand, NativeCommandSlot};
pub use observer::{NativeObserverPlayer, NativeObserverRoster};
pub use promotions::{PromotionFacts, PromotionScreen, PromotionScreenRequest};
pub use viewport::ControlBarViewport;

pub use game_engine::common::ini::ini_command_button::CommandButton;
pub use generals_presentation::command::{
    CommandAvailability, CommandBar, CommandContext, ScienceButtonState, ShortcutBar,
    ShortcutEntry, UnitCommandButton,
};
