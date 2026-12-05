//! Shared composition for the main menu and its shell navigation screens.

use gpui_kit::base::ColorTokens;
use gpui_kit::{FontWeight, IntoElement, ObjectFit, div, img, prelude::*, px, relative, rgba};
use std::path::Path;

pub(super) fn render(
    controls: impl IntoElement,
    backdrop: Option<&Path>,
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
            .p_10()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(320.))
                    .max_w(relative(0.90))
                    .max_h_full()
                    .gap_3()
                    .children(logo.map(|path| {
                        img(path)
                            .w_full()
                            .h(px(105.))
                            .object_fit(ObjectFit::Contain)
                    }))
                    .children(logo.is_none().then(|| {
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(colors.foreground)
                            .child("Generals Zero Hour")
                    }))
                    .child(
                        div()
                            .border_1()
                            .border_t_2()
                            .border_color(colors.primary)
                            .bg(rgba(0x0a1425de))
                            .child(controls),
                    ),
            ),
    )
}

pub(super) fn stage(backdrop: Option<&Path>, colors: &ColorTokens) -> gpui_kit::Div {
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
}
