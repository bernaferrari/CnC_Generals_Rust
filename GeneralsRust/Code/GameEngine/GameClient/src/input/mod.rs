//! The client's mouse: position, buttons, cursor and tooltip.
//!
//! The host translates keys itself, so the client has no keyboard device.

pub mod mouse;

pub use mouse::{CursorTooltipState, Mouse, MouseButton, MouseCursor, MouseDelta, MouseState};
