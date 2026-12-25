use crate::gui::game_window::{Color, GameWindow, Image, WindowWidget};

// PARITY_NOTE: the canonical Rust UI stores slider visuals in `WindowDrawData` and the concrete
// slider widgets. This facade exposes the C++ helper surface that is currently needed by callers.
// Disabled/hilite per-piece helpers can be added on demand if a direct caller appears.
