//! Shared composition for the main menu and its shell navigation screens.

use gpui_kit::base::ColorTokens;
use gpui_kit::{FontWeight, IntoElement, ObjectFit, div, img, prelude::*, px, relative, rgba};
use std::path::Path;

pub(super) fn render(
    controls: impl IntoElement,
    backdrop: Option<&Path>,
    colors: &ColorTokens,
) -> impl IntoElement {
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(colors.background)
        .children(backdrop.map(|path| {
            img(path)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
        }))
        .child(
            div()
                .absolute()
                .inset(px(24.))
                .border_1()
                .border_color(rgba(0xc2924599)),
        )
        .child(
            div()
                .relative()
                .flex()
                .justify_end()
                .items_start()
                .size_full()
                .p_10()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w(px(320.))
                        .max_w(relative(0.90))
                        .max_h_full()
                        .border_1()
                        .border_color(colors.border)
                        .bg(rgba(0x101923ef))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .border_b_1()
                                .border_color(colors.primary)
                                .px_6()
                                .py_5()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(colors.primary)
                                        .child("COMMAND & CONQUER"),
                                )
                                .child(
                                    div()
                                        .text_3xl()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(colors.foreground)
                                        .child("GENERALS"),
                                )
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.primary)
                                        .child("ZERO HOUR"),
                                ),
                        )
                        .child(controls),
                ),
        )
}
