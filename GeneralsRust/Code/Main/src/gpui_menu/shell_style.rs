//! Shared composition for the main menu and its shell navigation screens.

use gpui_kit::base::ColorTokens;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::{FontWeight, IntoElement, ObjectFit, div, img, prelude::*, px, relative, rgba};
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) enum StageBackdrop<'a> {
    Solid,
    Image(&'a Path),
    Live3D,
}

pub(super) fn render(
    controls: impl IntoElement,
    backdrop: StageBackdrop<'_>,
    logo: Option<&Path>,
    colors: &ColorTokens,
) -> impl IntoElement {
    stage(backdrop, colors).child(
        div()
            .relative()
            .flex()
            .justify_end()
            .items_start()
            .size_full()
            .px(px(44.))
            .py(px(38.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(336.))
                    .max_w(relative(0.92))
                    .max_h_full()
                    .gap_3()
                    .children(logo.map(|path| {
                        div()
                            .w_full()
                            .px_2()
                            .py_1()
                            .flex()
                            .justify_center()
                            .child(
                                img(path)
                                    .w_full()
                                    .h(px(116.))
                                    .object_fit(ObjectFit::Contain),
                            )
                    }))
                    .children(logo.is_none().then(|| {
                        div()
                            .px_3()
                            .py_2()
                            .border_l_2()
                            .border_color(rgba(0xe0b86cff))
                            .bg(rgba(0x071120cc))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(0xe0b86cff))
                                    .child("COMMAND & CONQUER"),
                            )
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(colors.foreground)
                                    .child("GENERALS: ZERO HOUR"),
                            )
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h(px(0.))
                            .flex_col()
                            .overflow_hidden()
                            .border_1()
                            .border_t_2()
                            .border_color(rgba(0x5268d8cc))
                            .bg(rgba(0x081324e6))
                            .shadow_lg()
                            .child(
                                div()
                                    .flex_1()
                                    .min_h(px(0.))
                                    .p_3()
                                    .overflow_y_scrollbar()
                                    .id("shell-command-panel")
                                    .child(controls),
                            ),
                    ),
            ),
    )
}

pub(super) fn stage(backdrop: StageBackdrop<'_>, colors: &ColorTokens) -> gpui_kit::Div {
    let base = div().relative().size_full().overflow_hidden();
    let base = match backdrop {
        StageBackdrop::Solid => base.bg(colors.background),
        StageBackdrop::Image(path) => base.bg(colors.background).child(
            img(path)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover),
        ),
        StageBackdrop::Live3D => base,
    };
    let dim = match backdrop {
        StageBackdrop::Live3D => rgba(0x050b1614),
        _ => rgba(0x050b1644),
    };
    base
        // Subtle atmospheric vignette so foreground command panels always read crisply.
        .child(div().absolute().inset_0().bg(dim))
        // Iconic Generals gold ruler frame inset.
        .child(
            div()
                .absolute()
                .inset(px(20.))
                .border_1()
                .border_color(rgba(0xc29245aa)),
        )
        .child(
            div()
                .absolute()
                .inset(px(23.))
                .border_1()
                .border_color(rgba(0x5268d840)),
        )
}
