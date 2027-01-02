//! The end-of-match result. The mission script decides when it shows.
use super::*;
use game_client::gui::ui_state::UiState;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Outcome {
    Victory,
    Defeat,
    Over,
}

/// The end-of-match result, drawn natively over a dimmed battlefield: a
/// tinted band across the screen with glowing rules and the localized
/// result title. The script banner still decides when it shows; only its
/// paint moves to GPUI.
#[derive(PartialEq)]
pub(super) struct Banner {
    outcome: Outcome,
    title: String,
}

impl Banner {
    pub(super) fn read(
        manager: &UiState,
    ) -> Option<Self> {
        let banner = manager.outcome_banner()?;
        Some(Self::named(banner.artwork, manager))
    }

    /// Picks the result from the retail artwork or panel name and its
    /// localized title, falling back to English when the string is missing.
    fn named(name: &str, manager: &UiState) -> Self {
        let (outcome, key, fallback) = if name.starts_with("Victor") {
            (Outcome::Victory, "GUI:Victory", "Victory")
        } else if name.starts_with("ObserverQuit") || name == "GameOver" {
            (Outcome::Over, "GUI:GameOver", "Game Over")
        } else if name.contains("Defeat") {
            (Outcome::Defeat, "GUI:Defeat", "Defeat")
        } else {
            (Outcome::Over, "GUI:GameOver", "Game Over")
        };
        let label = manager.fetch_game_text(key);
        let title = if label.is_empty() || label.starts_with("MISSING:") {
            fallback.to_owned()
        } else {
            label
        };
        Self {
            outcome,
            title: title.to_uppercase(),
        }
    }

    pub(super) fn paint(
        &self,
        layer: Div,
    ) -> Div {
        use gpui_kit::{linear_color_stop, linear_gradient};
        // Band tint, accent and title colour per result.
        let (tint, accent, ink) = match self.outcome {
            Outcome::Defeat => (0x2a0805f2, 0xff5a3cff, 0xffd9ccff),
            Outcome::Victory => (0x07202ef2, 0xffc84aff, 0xfff3d2ff),
            Outcome::Over => (0x0b1620f2, 0x8fb8c8ff, 0xe6f0f5ff),
        };
        let clear = tint & 0xffff_ff00;
        let fade = accent & 0xffff_ff00;
        // Two halves, each fading out toward its screen edge.
        let halves = |solid: u32, edge: u32| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .child(div().flex_1().h_full().bg(linear_gradient(
                    90.,
                    linear_color_stop(rgba(edge), 0.),
                    linear_color_stop(rgba(solid), 1.),
                )))
                .child(div().flex_1().h_full().bg(linear_gradient(
                    90.,
                    linear_color_stop(rgba(solid), 0.),
                    linear_color_stop(rgba(edge), 1.),
                )))
        };
        let rule = || {
            div()
                .relative()
                .w_full()
                .h(px(2.))
                .child(halves(accent, fade))
        };
        let band = div()
            .relative()
            .w_full()
            .py(px(22.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .child(halves(tint, clear))
            .child(
                div()
                    .relative()
                    .text_size(px(88.))
                    .line_height(px(96.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgba(ink))
                    .child(self.title.clone()),
            );
        layer.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .justify_center()
                .bg(rgba(0x0000_0099))
                .child(rule())
                .child(band)
                .child(rule()),
        )
    }
}
